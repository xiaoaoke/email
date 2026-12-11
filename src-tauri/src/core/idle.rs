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
    pub latest_message_id: Option<i64>,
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
            for (idx, acc) in accounts.into_iter().enumerate() {
                // 多账号启动错峰（每号间隔 1.5 秒），避免同 IP 瞬时并发 LOGIN 触发邮局频控
                let delay = Duration::from_millis((idx as u64) * 1500);
                self.start_for_account_with_delay(app.clone(), acc.id, delay);
            }
        }
    }

    pub fn start_for_account(&self, app: AppHandle, account_id: String) {
        self.start_for_account_with_delay(app, account_id, Duration::ZERO);
    }

    fn start_for_account_with_delay(
        &self,
        app: AppHandle,
        account_id: String,
        initial_delay: Duration,
    ) {
        let mut guard = self.tasks.lock().expect("IdleManager 锁异常");
        if let Some(old) = guard.remove(&account_id) {
            old.abort();
        }
        let aid = account_id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            if !initial_delay.is_zero() {
                tokio::time::sleep(initial_delay).await;
            }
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

pub fn emit_and_notify(
    app: &AppHandle,
    account_id: &str,
    account_email: &str,
    account_name: &str,
    new_messages: usize,
    latest_message_id: Option<i64>,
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
        latest_message_id,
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

fn read_sync_interval_secs(app: &AppHandle) -> u64 {
    app.state::<AppState>()
        .db
        .get_setting("sync_interval_secs")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u64>().ok())
        .map(|v| v.clamp(15, 120))
        .unwrap_or(20)
}

async fn run_idle_loop(app: AppHandle, account_id: String) {
    let mut backoff_secs = 5u64;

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
                    tokio::time::sleep(Duration::from_secs(20)).await;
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
                backoff_secs = 5;
                s
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(60);
                continue;
            }
        };

        // 0. 若该账号本地尚无收件箱记录（如导入备份后首次启动），先自动拉取远端文件夹列表
        let has_inbox = {
            let state = app.state::<AppState>();
            state
                .db
                .find_folder_by_role(&account.id, "inbox")
                .ok()
                .flatten()
                .is_some()
        };
        if !has_inbox {
            if let Ok(remote_folders) = imap::fetch_remote_folders(&mut session).await {
                let state = app.state::<AppState>();
                for rf in remote_folders {
                    let _ = state.db.upsert_folder(
                        &account.id,
                        &rf.display_name,
                        &rf.remote_name,
                        &rf.role,
                    );
                }
            }
        }

        // 1. 建连后立刻做一次收件箱增量同步（此时已 SELECT INBOX）
        if let Ok((new_count, latest_msg_id, latest_from, latest_from_addr, latest_subject)) =
            sync_inbox_once(&app, &account.id, &mut session, true).await
        {
            emit_and_notify(
                &app,
                &account.id,
                &account.email,
                &account.display_name,
                new_count,
                latest_msg_id,
                latest_from,
                latest_from_addr,
                latest_subject,
            );
        }

        // 2. 复用长连接 IDLE 监听：支持实时推送的服务器秒级唤醒；不主动推送的服务器按配置间隔（默认 20 秒）轻量检查，全程零重复 LOGIN
        let mut tick: u32 = 0;
        loop {
            tick = tick.wrapping_add(1);
            let interval_secs = read_sync_interval_secs(&app);

            let mut idle = session.idle();
            if idle.init().await.is_err() {
                tokio::time::sleep(Duration::from_secs(interval_secs)).await;
                break;
            }
            let (idle_wait, _interrupt) =
                idle.wait_with_timeout(Duration::from_secs(interval_secs));
            let wait_res = idle_wait.await;

            session = match idle.done().await {
                Ok(s) => s,
                Err(_) => break,
            };

            if wait_res.is_err() {
                break;
            }

            // 每 9 轮（默认约 3 分钟）附带同步一次最近已读/星标标志及远端删信对账，平时仅做极轻量新邮件检查
            let sync_flags = tick % 9 == 0;
            match sync_inbox_once(&app, &account.id, &mut session, sync_flags).await {
                Ok((new_count, latest_msg_id, latest_from, latest_from_addr, latest_subject)) => {
                    emit_and_notify(
                        &app,
                        &account.id,
                        &account.email,
                        &account.display_name,
                        new_count,
                        latest_msg_id,
                        latest_from,
                        latest_from_addr,
                        latest_subject,
                    );
                }
                Err(_) => break,
            }
        }

        tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
        backoff_secs = (backoff_secs * 2).min(60);
    }
}

async fn sync_inbox_once(
    app: &AppHandle,
    account_id: &str,
    session: &mut imap::ImapSession,
    refresh_flags: bool,
) -> anyhow::Result<(
    usize,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
)> {
    let inbox_id = {
        let state = app.state::<AppState>();
        match state.db.find_folder_by_role(account_id, "inbox")? {
            Some(f) => f.id,
            None => return Ok((0, None, None, None, None)),
        }
    };

    // 按 folder_id 串行化同步，防止与手动同步并发交错写回
    let lock = imap::folder_sync_lock(inbox_id);
    let _guard = lock.lock().await;

    let inbox_folder = {
        let state = app.state::<AppState>();
        match state.db.get_folder(inbox_id)? {
            Some(f) => f,
            None => return Ok((0, None, None, None, None)),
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
                                latest_message_id: None,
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

    let (latest_msg_id, latest_from, latest_from_addr, latest_subject) = match latest_header {
        Some(h) if inserted > 0 => {
            let msg_id = state
                .db
                .get_message_id_by_uid(inbox_folder.id, h.uid)
                .ok()
                .flatten();
            (
                msg_id,
                Some(if h.from_name.is_empty() {
                    h.from_addr.clone()
                } else {
                    h.from_name
                }),
                Some(h.from_addr),
                Some(h.subject),
            )
        }
        _ => (None, None, None, None),
    };

    Ok((
        inserted,
        latest_msg_id,
        latest_from,
        latest_from_addr,
        latest_subject,
    ))
}
