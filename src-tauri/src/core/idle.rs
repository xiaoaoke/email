use crate::core::{imap, oauth, proxy};
use crate::AppState;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailUpdatedPayload {
    pub account_id: String,
    pub account_email: String,
    pub account_name: String,
    pub new_messages: usize,
    pub latest_from: Option<String>,
    pub latest_from_addr: Option<String>,
    pub latest_subject: Option<String>,
}

pub struct IdleManager {
    tasks: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl IdleManager {
    pub fn new() -> Self {
        Self {
            tasks: Mutex::new(HashMap::new()),
        }
    }

    pub fn start_all(&self, app: AppHandle) {
        let state = app.state::<AppState>();
        if let Ok(accounts) = state.db.list_accounts() {
            for acc in accounts {
                self.start_for_account(app.clone(), acc.id);
            }
        }
    }

    pub fn start_for_account(&self, app: AppHandle, account_id: String) {
        let mut guard = self.tasks.lock().expect("IdleManager 锁异常");
        if let Some(old) = guard.remove(&account_id) {
            old.abort();
        }
        let aid = account_id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            run_idle_loop(app, aid).await;
        });
        guard.insert(account_id, handle);
    }

    pub fn stop_for_account(&self, account_id: &str) {
        let mut guard = self.tasks.lock().expect("IdleManager 锁异常");
        if let Some(handle) = guard.remove(account_id) {
            handle.abort();
        }
    }
}

fn emit_and_notify(
    app: &AppHandle,
    account_id: &str,
    account_email: &str,
    account_name: &str,
    new_messages: usize,
    latest_from: Option<String>,
    latest_from_addr: Option<String>,
    latest_subject: Option<String>,
) {
    if new_messages == 0 {
        return;
    }

    let payload = MailUpdatedPayload {
        account_id: account_id.to_string(),
        account_email: account_email.to_string(),
        account_name: account_name.to_string(),
        new_messages,
        latest_from: latest_from.clone(),
        latest_from_addr,
        latest_subject: latest_subject.clone(),
    };

    let popup_enabled = app
        .state::<AppState>()
        .db
        .get_setting("notify_popup_enabled")
        .ok()
        .flatten()
        .map(|v| v != "false")
        .unwrap_or(true);

    if popup_enabled {
        // 1. 弹出独立置顶右下角桌面提醒窗口（不受未安装 AUMID 与系统勿扰限制，托盘隐藏时 100% 必弹）
        crate::show_mail_popup(app, &payload);

        // 2. 同时尝试发送 Windows 原生通知作为补充
        let title = format!("收到新邮件 · {account_name}");
        let body = match (&latest_from, &latest_subject) {
            (Some(from), Some(subj)) if new_messages == 1 => format!("{from}：{subj}"),
            (Some(from), Some(subj)) => format!("{from}：{subj}（共 {new_messages} 封新邮件）"),
            _ => format!("您有 {new_messages} 封新邮件"),
        };
        let _ = app.notification().builder().title(&title).body(&body).show();
    }

    // 3. 推送主窗口前端事件（刷新列表 + 播放 tixing.mp3）
    let _ = app.emit("mail-updated", payload);
}

async fn run_idle_loop(app: AppHandle, account_id: String) {
    let mut backoff_secs = 3u64;

    loop {
        let (account, proxy_cfg) = {
            let state = app.state::<AppState>();
            let acc = match state.db.get_account(&account_id) {
                Ok(Some(a)) => a,
                _ => return,
            };
            let p = proxy::load_proxy_config(&state.db);
            (acc, p)
        };

        let credential = {
            let state = app.state::<AppState>();
            match oauth::resolve_credential(&state.db, &account, &proxy_cfg).await {
                Ok(c) => c,
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(15)).await;
                    continue;
                }
            }
        };

        let mut session = match imap::connect_and_login(
            &account.imap_host,
            account.imap_port,
            &account.email,
            &credential,
            &account.auth_type,
            Some(&proxy_cfg),
        )
        .await
        {
            Ok(s) => {
                backoff_secs = 3;
                s
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        // 1. 建连后立刻做一次收件箱增量同步
        if let Ok((new_count, latest_from, latest_from_addr, latest_subject)) =
            sync_inbox_once(&app, &account.id, &mut session, true).await
        {
            emit_and_notify(
                &app,
                &account.id,
                &account.email,
                &account.display_name,
                new_count,
                latest_from,
                latest_from_addr,
                latest_subject,
            );
        }

        // 2. 长连接 IDLE 监听：支持实时推送的服务器秒级唤醒；不主动推送的服务器最多 10 秒唤醒检查一次
        let mut tick: u32 = 0;
        loop {
            tick = tick.wrapping_add(1);
            let inbox_remote = {
                let state = app.state::<AppState>();
                state
                    .db
                    .find_folder_by_role(&account.id, "inbox")
                    .ok()
                    .flatten()
                    .map(|f| f.remote_name)
                    .unwrap_or_else(|| "INBOX".to_string())
            };

            if session.select(&inbox_remote).await.is_err() {
                break;
            }

            let mut idle = session.idle();
            if idle.init().await.is_err() {
                // 不支持 IDLE 的服务器：在同一长连接上每 10 秒检查一次，无需重复登录
                tokio::time::sleep(Duration::from_secs(10)).await;
                break;
            }

            let (idle_wait, _interrupt) = idle.wait_with_timeout(Duration::from_secs(10));
            let wait_res = idle_wait.await;

            session = match idle.done().await {
                Ok(s) => s,
                Err(_) => break,
            };

            if wait_res.is_err() {
                break;
            }

            // 每 6 轮（约 1 分钟）附带刷新一次最近已读/星标标志，其余每 10 秒只做极轻量新邮件检查
            let sync_flags = tick % 6 == 0;
            match sync_inbox_once(&app, &account.id, &mut session, sync_flags).await {
                Ok((new_count, latest_from, latest_from_addr, latest_subject)) => {
                    emit_and_notify(
                        &app,
                        &account.id,
                        &account.email,
                        &account.display_name,
                        new_count,
                        latest_from,
                        latest_from_addr,
                        latest_subject,
                    );
                }
                Err(_) => break,
            }
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn sync_inbox_once(
    app: &AppHandle,
    account_id: &str,
    session: &mut imap::ImapSession,
    refresh_flags: bool,
) -> anyhow::Result<(usize, Option<String>, Option<String>, Option<String>)> {
    let inbox_id = {
        let state = app.state::<AppState>();
        match state.db.find_folder_by_role(account_id, "inbox")? {
            Some(f) => f.id,
            None => return Ok((0, None, None, None)),
        }
    };

    // 按 folder_id 串行化同步，防止与手动同步并发交错写回
    let lock = imap::folder_sync_lock(inbox_id);
    let _guard = lock.lock().await;

    let inbox_folder = {
        let state = app.state::<AppState>();
        match state.db.get_folder(inbox_id)? {
            Some(f) => f,
            None => return Ok((0, None, None, None)),
        }
    };

    let sync_res = imap::sync_folder_headers(session, &inbox_folder).await?;
    let latest_header = sync_res
        .headers
        .iter()
        .max_by_key(|h| (h.date_ts, h.uid))
        .cloned();

    let state = app.state::<AppState>();
    let inserted = state.db.commit_synced_headers(
        account_id,
        inbox_folder.id,
        inbox_folder.uid_validity,
        inbox_folder.last_synced_uid,
        sync_res.uid_validity,
        sync_res.reset_folder,
        sync_res.new_last_uid,
        &sync_res.headers,
    )?;

    if refresh_flags && !sync_res.reset_folder {
        if let Ok(Some((min_uid, max_uid, _))) = state.db.get_folder_uid_bounds(inbox_folder.id) {
            let flag_min = max_uid.saturating_sub(80).max(min_uid);
            if let Ok(flags) = imap::fetch_recent_flags(
                session,
                &inbox_folder.remote_name,
                sync_res.uid_validity,
                flag_min,
                max_uid,
            )
            .await
            {
                if let Ok(removed) =
                    state
                        .db
                        .sync_remote_flags(inbox_folder.id, flag_min, max_uid, &flags)
                {
                    // 如果另一端删/移走了邮件，静默通知前端刷新列表（new_count = 0 不弹新邮件提醒）
                    if removed > 0 && inserted == 0 {
                        let _ = app.emit(
                            "mail-updated",
                            MailUpdatedPayload {
                                account_id: account_id.to_string(),
                                account_email: String::new(),
                                account_name: String::new(),
                                new_messages: 0,
                                latest_from: None,
                                latest_from_addr: None,
                                latest_subject: None,
                            },
                        );
                    }
                }
            }
        }
    }

    let (latest_from, latest_from_addr, latest_subject) = match latest_header {
        Some(h) if inserted > 0 => (
            Some(if h.from_name.is_empty() {
                h.from_addr.clone()
            } else {
                h.from_name
            }),
            Some(h.from_addr),
            Some(h.subject),
        ),
        _ => (None, None, None),
    };

    Ok((inserted, latest_from, latest_from_addr, latest_subject))
}
