use crate::core::{idle, imap, keyring, mime, oauth, providers, proxy, smtp, translate};
use crate::storage::db::{
    Account, AttachmentListItem, ContactSuggestion, Folder, LocalDraft, MessageDetail,
    MessageSummary, ThreadItem,
};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

// 保存草稿与清理引用文件之间不能出现“已读完引用但尚未删除”的空窗。
static DRAFT_FILES: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

static MESSAGE_DETAIL_LOCKS: OnceLock<Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

fn message_detail_lock(message_id: i64) -> Arc<tokio::sync::Mutex<()>> {
    let map = MESSAGE_DETAIL_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(message_id)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub status: String,
    pub version: String,
    pub db_path: String,
    pub account_count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub email: String,
    pub display_name: String,
    pub provider_id: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub use_ssl: bool,
    pub password: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub synced_folders: usize,
    pub new_messages: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountInput {
    pub account_id: String,
    pub display_name: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub use_ssl: bool,
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendEmailInput {
    pub account_id: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    pub subject: String,
    pub text_plain: String,
    pub text_html: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub attachment_paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDraftInput {
    pub id: Option<String>,
    pub account_id: String,
    pub mode: String,
    pub to_text: String,
    pub cc_text: String,
    pub bcc_text: String,
    pub subject: String,
    pub body_html: String,
    pub body_plain: String,
    pub attachments: Vec<String>,
    pub quoted_html: Option<String>,
    pub quoted_plain: Option<String>,
    pub quoted_meta_json: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_header: Option<String>,
}

#[tauri::command]
pub fn health_check(state: State<'_, AppState>) -> Result<HealthStatus, String> {
    let account_count = state
        .db
        .account_count()
        .map_err(|e| format!("查询数据库失败: {e}"))?;

    Ok(HealthStatus {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        db_path: state.db.db_path(),
        account_count,
    })
}

#[tauri::command]
pub fn detect_provider(email: String) -> Option<providers::ProviderPreset> {
    providers::detect_by_email(&email)
}

#[tauri::command]
pub fn list_providers() -> Vec<providers::ProviderPreset> {
    providers::all_presets()
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkOAuthSettings {
    pub proxy: proxy::ProxyConfig,
    pub oauth: oauth::OAuthClientSettings,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthAccountInput {
    pub email: String,
    pub display_name: String,
    pub provider_id: String, // "gmail" | "outlook"
}

#[tauri::command]
pub fn get_network_oauth_settings(state: State<'_, AppState>) -> NetworkOAuthSettings {
    NetworkOAuthSettings {
        proxy: proxy::load_proxy_config(&state.db),
        oauth: oauth::load_oauth_settings(&state.db),
    }
}

#[tauri::command]
pub fn save_network_oauth_settings(
    state: State<'_, AppState>,
    settings: NetworkOAuthSettings,
) -> Result<(), String> {
    proxy::save_proxy_config(&state.db, &settings.proxy)
        .map_err(|e| format!("保存代理配置失败: {e:#}"))?;
    oauth::save_oauth_settings(&state.db, &settings.oauth)
        .map_err(|e| format!("保存 OAuth 配置失败: {e:#}"))?;
    Ok(())
}

#[tauri::command]
pub async fn test_account_connection(
    state: State<'_, AppState>,
    input: AccountInput,
) -> Result<String, String> {
    let proxy_cfg = proxy::load_proxy_config(&state.db);
    imap::test_connection(
        input.imap_host.trim(),
        input.imap_port,
        input.email.trim(),
        &input.password,
        "password",
        Some(&proxy_cfg),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;
    Ok("IMAP 连接与鉴权测试成功".to_string())
}

#[tauri::command]
pub async fn add_oauth_account(
    app: AppHandle,
    state: State<'_, AppState>,
    input: OAuthAccountInput,
) -> Result<Account, String> {
    let email = input.email.trim().to_string();
    if email.is_empty() {
        return Err("请先输入要登录的邮箱地址".to_string());
    }

    let (imap_host, imap_port, smtp_host, smtp_port) = match input.provider_id.as_str() {
        "gmail" => ("imap.gmail.com", 993u16, "smtp.gmail.com", 465u16),
        "outlook" => ("outlook.office365.com", 993u16, "smtp-mail.outlook.com", 587u16),
        other => return Err(format!("不支持 OAuth2 授权的服务商: {other}")),
    };

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let oauth_cfg = oauth::load_oauth_settings(&state.db);

    // 1. 拉起浏览器完成 OAuth2 PKCE 授权并换取令牌
    let token_bundle = oauth::authorize_in_browser(
        &app,
        &input.provider_id,
        &oauth_cfg,
        &email,
        &proxy_cfg,
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    // 2. 用 access_token 测试 IMAP XOAUTH2 登录并拉取文件夹
    let mut session = imap::connect_and_login(
        imap_host,
        imap_port,
        &email,
        &token_bundle.access_token,
        "oauth2",
        Some(&proxy_cfg),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    let remote_folders = imap::fetch_remote_folders(&mut session)
        .await
        .map_err(|e| format!("{e:#}"))?;

    let account_id = Uuid::new_v4().to_string();
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let display_name = if input.display_name.trim().is_empty() {
        email.clone()
    } else {
        input.display_name.trim().to_string()
    };

    let account = Account {
        id: account_id.clone(),
        email: email.clone(),
        display_name,
        provider_id: input.provider_id,
        auth_type: "oauth2".to_string(),
        imap_host: imap_host.to_string(),
        imap_port,
        smtp_host: smtp_host.to_string(),
        smtp_port,
        use_ssl: true,
        sort_order: 0,
        created_at: now_ts,
    };

    oauth::save_token_bundle(&account_id, &token_bundle).map_err(|e| format!("{e:#}"))?;

    if let Err(e) = state.db.insert_account(&account) {
        let _ = keyring::delete_password(&account_id);
        let _ = session.logout().await;
        return Err(format!("保存账号失败（可能邮箱已存在）: {e}"));
    }

    for rf in remote_folders {
        if let Ok(folder) =
            state
                .db
                .upsert_folder(&account_id, &rf.display_name, &rf.remote_name, &rf.role)
        {
            if folder.role == "inbox" {
                if let Ok(sync_res) = imap::sync_folder_headers(&mut session, &folder).await {
                    let _ = state.db.commit_synced_headers(
                        &account_id,
                        folder.id,
                        folder.uid_validity,
                        folder.last_synced_uid,
                        sync_res.uid_validity,
                        sync_res.reset_folder,
                        sync_res.new_last_uid,
                        &sync_res.headers,
                    );
                }
            }
        }
    }

    let _ = session.logout().await;
    state
        .idle_manager
        .start_for_account(app, account.id.clone());
    Ok(account)
}

#[tauri::command]
pub async fn add_account(
    app: AppHandle,
    state: State<'_, AppState>,
    input: AccountInput,
) -> Result<Account, String> {
    let email = input.email.trim().to_string();
    let imap_host = input.imap_host.trim().to_string();
    let smtp_host = input.smtp_host.trim().to_string();

    if email.is_empty() || imap_host.is_empty() || smtp_host.is_empty() || input.password.is_empty() {
        return Err("请填写完整的邮箱地址、IMAP/SMTP 服务器和授权码".to_string());
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let mut session = imap::connect_and_login(
        &imap_host,
        input.imap_port,
        &email,
        &input.password,
        "password",
        Some(&proxy_cfg),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    let remote_folders = imap::fetch_remote_folders(&mut session)
        .await
        .map_err(|e| format!("{e:#}"))?;

    let account_id = Uuid::new_v4().to_string();
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let display_name = if input.display_name.trim().is_empty() {
        email.clone()
    } else {
        input.display_name.trim().to_string()
    };

    let account = Account {
        id: account_id.clone(),
        email: email.clone(),
        display_name,
        provider_id: input.provider_id,
        auth_type: "password".to_string(),
        imap_host,
        imap_port: input.imap_port,
        smtp_host,
        smtp_port: input.smtp_port,
        use_ssl: input.use_ssl,
        sort_order: 0,
        created_at: now_ts,
    };

    keyring::save_password(&account_id, &input.password).map_err(|e| format!("{e:#}"))?;

    if let Err(e) = state.db.insert_account(&account) {
        let _ = keyring::delete_password(&account_id);
        let _ = session.logout().await;
        return Err(format!("保存账号失败（可能邮箱已存在）: {e}"));
    }

    for rf in remote_folders {
        if let Ok(folder) =
            state
                .db
                .upsert_folder(&account_id, &rf.display_name, &rf.remote_name, &rf.role)
        {
            if folder.role == "inbox" {
                if let Ok(sync_res) = imap::sync_folder_headers(&mut session, &folder).await {
                    let _ = state.db.commit_synced_headers(
                        &account_id,
                        folder.id,
                        folder.uid_validity,
                        folder.last_synced_uid,
                        sync_res.uid_validity,
                        sync_res.reset_folder,
                        sync_res.new_last_uid,
                        &sync_res.headers,
                    );
                }
            }
        }
    }

    let _ = session.logout().await;
    state
        .idle_manager
        .start_for_account(app, account.id.clone());
    Ok(account)
}

#[tauri::command]
pub fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>, String> {
    state
        .db
        .list_accounts()
        .map_err(|e| format!("读取账号列表失败: {e}"))
}

#[tauri::command]
pub fn rename_account(
    state: State<'_, AppState>,
    account_id: String,
    display_name: String,
) -> Result<(), String> {
    let trimmed = display_name.trim();
    let final_name = if trimmed.is_empty() {
        state
            .db
            .get_account(&account_id)
            .map_err(|e| format!("查询账号失败: {e}"))?
            .map(|a| a.email)
            .ok_or_else(|| "账号不存在".to_string())?
    } else {
        trimmed.to_string()
    };
    state
        .db
        .rename_account(&account_id, &final_name)
        .map_err(|e| format!("修改账号显示名称失败: {e}"))
}

#[tauri::command]
pub async fn update_account(
    app: AppHandle,
    state: State<'_, AppState>,
    input: UpdateAccountInput,
) -> Result<Account, String> {
    let existing = state
        .db
        .get_account(&input.account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "账号不存在".to_string())?;

    let imap_host = input.imap_host.trim().to_string();
    let smtp_host = input.smtp_host.trim().to_string();
    if imap_host.is_empty() || smtp_host.is_empty() {
        return Err("请填写完整的 IMAP 和 SMTP 服务器地址".to_string());
    }
    if input.imap_port == 0 || input.smtp_port == 0 {
        return Err("服务器端口号必须大于 0".to_string());
    }

    let display_name = if input.display_name.trim().is_empty() {
        existing.email.clone()
    } else {
        input.display_name.trim().to_string()
    };

    let new_password = input
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let host_changed = imap_host != existing.imap_host || input.imap_port != existing.imap_port;
    let proxy_cfg = proxy::load_proxy_config(&state.db);

    // 若更新了授权码或修改了 IMAP 服务器地址，先做连通性测试，避免把有效账号改坏
    if let Some(ref pwd) = new_password {
        if existing.auth_type == "oauth2" {
            return Err("OAuth2 授权账号不支持直接修改密码，请通过重新授权更新令牌".to_string());
        }
        let mut session = imap::connect_and_login(
            &imap_host,
            input.imap_port,
            &existing.email,
            pwd,
            "password",
            Some(&proxy_cfg),
        )
        .await
        .map_err(|e| format!("新授权码或服务器连接验证失败: {e:#}"))?;
        let _ = session.logout().await;
    } else if host_changed {
        let cred = oauth::resolve_credential(&state.db, &existing, &proxy_cfg)
            .await
            .map_err(|e| format!("读取原凭据失败: {e:#}"))?;
        let mut session = imap::connect_and_login(
            &imap_host,
            input.imap_port,
            &existing.email,
            &cred,
            &existing.auth_type,
            Some(&proxy_cfg),
        )
        .await
        .map_err(|e| format!("新 IMAP 服务器连接验证失败: {e:#}"))?;
        let _ = session.logout().await;
    }

    let cleanup = if host_changed {
        let guard = DRAFT_FILES.write().await;
        Some((guard, draft_file_keys(&state, None)?))
    } else {
        None
    };
    if let Some(ref pwd) = new_password {
        keyring::save_password(&existing.id, pwd)
            .map_err(|e| format!("更新系统凭据失败: {e:#}"))?;
    }
    state
        .db
        .update_account(
            &existing.id,
            &display_name,
            &imap_host,
            input.imap_port,
            &smtp_host,
            input.smtp_port,
            input.use_ssl,
        )
        .map_err(|e| format!("保存账号配置失败: {e}"))?;

    let cleaned = if let Some((_guard, protected)) = cleanup {
        clean_account_cache(&state, &existing.id, protected).await
    } else {
        Ok(())
    };

    // 重启该账号的后台长连接，使新服务器或新凭据立即生效
    state.idle_manager.stop_for_account(&existing.id);
    state
        .idle_manager
        .start_for_account(app, existing.id.clone());
    cleaned.map_err(|err| format!("账号配置已更新，但{err}"))?;

    state
        .db
        .get_account(&existing.id)
        .map_err(|e| format!("读取更新后账号失败: {e}"))?
        .ok_or_else(|| "账号更新后不存在".to_string())
}

#[tauri::command]
pub fn reorder_accounts(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<(), String> {
    state
        .db
        .reorder_accounts(&account_ids)
        .map_err(|e| format!("保存账号排序失败: {e}"))
}

#[tauri::command]
pub async fn delete_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<(), String> {
    let parsed_uuid = Uuid::parse_str(account_id.trim())
        .map_err(|_| "非法的账号 ID 格式".to_string())?;
    let safe_id = parsed_uuid.to_string();

    let _guard = DRAFT_FILES.write().await;
    let protected = draft_file_keys(&state, Some(&safe_id))?;
    state.idle_manager.stop_for_account(&safe_id);
    let deleted = state
        .db
        .delete_account(&safe_id)
        .map_err(|e| format!("删除账号失败: {e}"))?;
    if deleted == 0 {
        return Err("账号不存在或已被删除".to_string());
    }

    let mut cleanup_errors = Vec::new();
    if let Err(e) = keyring::delete_password(&safe_id) {
        cleanup_errors.push(format!("清理系统凭据失败: {e:#}"));
    }

    if let Err(err) = clean_account_cache(&state, &safe_id, protected).await {
        cleanup_errors.push(err);
    }

    if !cleanup_errors.is_empty() {
        return Err(format!("账号已移除，但{}", cleanup_errors.join("；")));
    }
    Ok(())
}

#[tauri::command]
pub fn list_folders(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<Vec<Folder>, String> {
    state
        .db
        .list_folders(account_id.as_deref())
        .map_err(|e| format!("读取文件夹失败: {e}"))
}

#[tauri::command]
pub async fn sync_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<String>,
    folder_id: Option<i64>,
) -> Result<SyncSummary, String> {
    let accounts = if let Some(aid) = account_id {
        match state
            .db
            .get_account(&aid)
            .map_err(|e| format!("查询账号失败: {e}"))?
        {
            Some(a) => vec![a],
            None => return Err("账号不存在".to_string()),
        }
    } else {
        state
            .db
            .list_accounts()
            .map_err(|e| format!("查询账号列表失败: {e}"))?
    };

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let mut synced_folders = 0usize;
    let mut new_messages = 0usize;
    let mut errors = Vec::new();

    for account in accounts {
        let credential = match oauth::resolve_credential(&state.db, &account, &proxy_cfg).await {
            Ok(p) => p,
            Err(e) => {
                errors.push(format!("{}: 读取凭据失败 ({e:#})", account.email));
                continue;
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
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{}: {e:#}", account.email));
                continue;
            }
        };

        if let Ok(remote_folders) = imap::fetch_remote_folders(&mut session).await {
            for rf in remote_folders {
                let _ = state.db.upsert_folder(
                    &account.id,
                    &rf.display_name,
                    &rf.remote_name,
                    &rf.role,
                );
            }
        }

        let target_folders = if let Some(fid) = folder_id {
            match state
                .db
                .get_folder(fid)
                .map_err(|e| format!("查询文件夹失败: {e}"))?
            {
                Some(f) if f.account_id == account.id => vec![f],
                _ => vec![],
            }
        } else {
            state
                .db
                .list_folders(Some(&account.id))
                .map_err(|e| format!("查询文件夹失败: {e}"))?
                .into_iter()
                .filter(|f| f.role == "inbox" || f.role == "sent")
                .collect()
        };

        for folder in target_folders {
            let lock = imap::folder_sync_lock(folder.id);
            let _guard = lock.lock().await;
            let fresh_folder = match state.db.get_folder(folder.id) {
                Ok(Some(f)) => f,
                _ => continue,
            };
            match imap::sync_folder_headers(&mut session, &fresh_folder).await {
                Ok(sync_res) => {
                    if let Ok(count) = state.db.commit_synced_headers(
                        &account.id,
                        fresh_folder.id,
                        fresh_folder.uid_validity,
                        fresh_folder.last_synced_uid,
                        sync_res.uid_validity,
                        sync_res.reset_folder,
                        sync_res.new_last_uid,
                        &sync_res.headers,
                    ) {
                        synced_folders += 1;
                        new_messages += count;
                        // 任何通道同步收件箱发现新邮件（非首次全量初始化），均统一触发弹窗与声音提醒，避免被抢跑吞掉
                        if count > 0
                            && fresh_folder.role == "inbox"
                            && fresh_folder.last_synced_uid > 0
                        {
                            let latest = sync_res
                                .headers
                                .iter()
                                .max_by_key(|h| (h.date_ts, h.uid));
                            let latest_msg_id = latest.and_then(|h| {
                                state
                                    .db
                                    .get_message_id_by_uid(fresh_folder.id, h.uid)
                                    .ok()
                                    .flatten()
                            });
                            idle::emit_and_notify(
                                &app,
                                &account.id,
                                &account.email,
                                &account.display_name,
                                count,
                                latest_msg_id,
                                latest.map(|h| {
                                    if h.from_name.is_empty() {
                                        h.from_addr.clone()
                                    } else {
                                        h.from_name.clone()
                                    }
                                }),
                                latest.map(|h| h.from_addr.clone()),
                                latest.map(|h| h.subject.clone()),
                            );
                        }
                    }
                    // 轻量同步最近已有邮件的已读/星标标志（保持多端状态一致）
                    if !sync_res.reset_folder {
                        if let Ok(Some((min_uid, max_uid, _))) =
                            state.db.get_folder_uid_bounds(fresh_folder.id)
                        {
                            let flag_min = max_uid.saturating_sub(120).max(min_uid);
                            if let Ok(flags) = imap::fetch_recent_flags(
                                &mut session,
                                &fresh_folder.remote_name,
                                sync_res.uid_validity,
                                flag_min,
                                max_uid,
                            )
                            .await
                            {
                                let _ = state.db.sync_remote_flags(
                                    fresh_folder.id,
                                    flag_min,
                                    max_uid,
                                    &flags,
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("{} [{}]: {e:#}", account.email, fresh_folder.name));
                }
            }
        }

        let _ = session.logout().await;
    }

    if synced_folders == 0 && !errors.is_empty() {
        return Err(errors.join("；"));
    }

    Ok(SyncSummary {
        synced_folders,
        new_messages,
        errors,
    })
}

#[tauri::command]
pub async fn load_older_messages(
    state: State<'_, AppState>,
    folder_id: i64,
    limit: Option<usize>,
) -> Result<usize, String> {
    let folder_lock = imap::folder_sync_lock(folder_id);
    let _folder_guard = folder_lock.lock().await;

    let folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询文件夹失败: {e}"))?
        .ok_or_else(|| "文件夹不存在".to_string())?;

    let account = state
        .db
        .get_account(&folder.account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;

    let Some((min_uid, _, _)) = state
        .db
        .get_folder_uid_bounds(folder_id)
        .map_err(|e| format!("查询本地邮件边界失败: {e}"))?
    else {
        return Ok(0);
    };

    if min_uid <= 1 {
        return Ok(0);
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("{e:#}"))?;
    let mut session = imap::connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        &credential,
        &account.auth_type,
        Some(&proxy_cfg),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    let older_headers = imap::fetch_older_headers(
        &mut session,
        &folder.remote_name,
        folder.uid_validity,
        min_uid,
        limit.unwrap_or(50),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    let _ = session.logout().await;

    let inserted = state
        .db
        .insert_older_headers(&account.id, folder_id, folder.uid_validity, &older_headers)
        .map_err(|e| format!("写入历史邮件失败: {e}"))?;

    Ok(inserted)
}

#[tauri::command]
pub fn list_messages(
    state: State<'_, AppState>,
    scope: String,
    account_id: Option<String>,
    folder_id: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<MessageSummary>, String> {
    state
        .db
        .list_messages(
            &scope,
            account_id.as_deref(),
            folder_id,
            limit.unwrap_or(200),
            offset.unwrap_or(0),
        )
        .map_err(|e| format!("查询邮件列表失败: {e}"))
}

#[tauri::command]
pub async fn get_message_detail(
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<MessageDetail, String> {
    // 按 message_id 串行化首次正文下载与附件表写入，防止并发打开导致先返回的 attachment.id 被覆盖失效
    let detail_lock = message_detail_lock(message_id);
    let _detail_guard = detail_lock.lock().await;

    let (
        account_id,
        folder_id,
        uid,
        rfc_message_id,
        subject,
        from_name,
        from_addr,
        reply_to,
        to_json,
        cc_json,
        date_ts,
        was_seen,
        is_flagged,
        was_body_fetched,
        cached_eml,
    ) = state
        .db
        .get_message_meta(message_id)
        .map_err(|e| format!("查询邮件元数据失败: {e}"))?
        .ok_or_else(|| "邮件不存在".to_string())?;

    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;

    let folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询文件夹失败: {e}"))?
        .ok_or_else(|| "所属文件夹不存在".to_string())?;

    // 缓存路径严格包含 uid_validity 代次，防止邮箱重建后命中旧 .eml 与旧附件
    let msg_cache_dir = state
        .cache_dir
        .join(&account_id)
        .join(folder_id.to_string())
        .join(folder.uid_validity.to_string());
    let expected_eml_path = msg_cache_dir.join(format!("{uid}.eml"));
    let eml_path = cached_eml
        .map(PathBuf::from)
        .filter(|p| p.starts_with(&msg_cache_dir))
        .unwrap_or(expected_eml_path);

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let downloaded_now = !eml_path.exists();
    if downloaded_now {
        let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
            .await
            .map_err(|e| format!("{e:#}"))?;
        imap::download_eml_if_needed(
            &account,
            &credential,
            Some(&proxy_cfg),
            &folder.remote_name,
            folder.uid_validity,
            uid,
            &eml_path,
        )
        .await
        .map_err(|e| format!("{e:#}"))?;
    }

    let attach_dir = msg_cache_dir.join(format!("{uid}_attachments"));
    let parsed = mime::parse_eml_file(&eml_path, &attach_dir)
        .await
        .map_err(|e| format!("{e:#}"))?;

    // 仅在首次拉取正文时写入缓存与附件记录，避免重复打开导致附件 ID 变更失效；
    // 已缓存邮件仅刷新 snippet（兼容摘要提取优化）
    // 旧版附件使用带编号的文件名。首次重开刷新路径，之后保持附件 ID 稳定。
    let paths_changed = if was_body_fetched && !downloaded_now {
        let stored = state
            .db
            .list_attachments(message_id)
            .map_err(|e| format!("查询附件列表失败: {e}"))?;
        stored.iter().map(|a| a.saved_path.as_deref()).ne(parsed
            .attachments
            .iter()
            .map(|a| Some(a.saved_path.as_str())))
    } else {
        false
    };
    if !was_body_fetched || downloaded_now || paths_changed {
        state
            .db
            .update_message_body_cache(
                message_id,
                &eml_path.to_string_lossy(),
                &parsed.snippet,
                &parsed.attachments,
            )
            .map_err(|e| format!("缓存邮件解析结果失败: {e}"))?;
    } else {
        let _ = state.db.update_message_snippet(message_id, &parsed.snippet);
    }

    if !was_seen {
        let _ = state.db.set_message_seen(message_id, true);
        if let Ok(credential) = oauth::resolve_credential(&state.db, &account, &proxy_cfg).await {
            let remote_folder = folder.remote_name.clone();
            let uid_validity = folder.uid_validity;
            let acc_clone = account.clone();
            let proxy_clone = proxy_cfg.clone();
            tokio::spawn(async move {
                let _ = imap::update_remote_flag(
                    &acc_clone,
                    &credential,
                    Some(&proxy_clone),
                    &remote_folder,
                    uid_validity,
                    uid,
                    "\\Seen",
                    true,
                )
                .await;
            });
        }
    }

    let attachments = state
        .db
        .list_attachments(message_id)
        .map_err(|e| format!("查询附件列表失败: {e}"))?;
    let references = state
        .db
        .get_message_references(message_id)
        .unwrap_or_default();

    let to: Vec<String> = serde_json::from_str(&to_json).unwrap_or_default();
    let cc: Vec<String> = serde_json::from_str(&cc_json).unwrap_or_default();

    Ok(MessageDetail {
        id: message_id,
        account_id,
        folder_id,
        uid,
        message_id: rfc_message_id,
        references,
        subject,
        from_name,
        from_addr,
        reply_to,
        to,
        cc,
        date_ts,
        is_seen: true,
        is_flagged,
        text_plain: parsed.text_plain,
        text_html: parsed.text_html,
        attachments,
    })
}

#[tauri::command]
pub async fn set_message_seen(
    state: State<'_, AppState>,
    message_id: i64,
    is_seen: bool,
) -> Result<(), String> {
    let meta = state
        .db
        .get_message_meta(message_id)
        .map_err(|e| format!("查询邮件失败: {e}"))?
        .ok_or_else(|| "邮件不存在".to_string())?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;
    let folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询文件夹失败: {e}"))?
        .ok_or_else(|| "所属文件夹不存在".to_string())?;

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("读取账号凭据失败: {e:#}"))?;

    imap::update_remote_flag(
        &account,
        &credential,
        Some(&proxy_cfg),
        &folder.remote_name,
        folder.uid_validity,
        uid,
        "\\Seen",
        is_seen,
    )
    .await
    .map_err(|e| format!("同步已读状态到服务器失败: {e:#}"))?;

    state
        .db
        .set_message_seen(message_id, is_seen)
        .map_err(|e| format!("更新本地已读状态失败: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn set_message_flagged(
    state: State<'_, AppState>,
    message_id: i64,
    is_flagged: bool,
) -> Result<(), String> {
    let meta = state
        .db
        .get_message_meta(message_id)
        .map_err(|e| format!("查询邮件失败: {e}"))?
        .ok_or_else(|| "邮件不存在".to_string())?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;
    let folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询文件夹失败: {e}"))?
        .ok_or_else(|| "所属文件夹不存在".to_string())?;

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("读取账号凭据失败: {e:#}"))?;

    imap::update_remote_flag(
        &account,
        &credential,
        Some(&proxy_cfg),
        &folder.remote_name,
        folder.uid_validity,
        uid,
        "\\Flagged",
        is_flagged,
    )
    .await
    .map_err(|e| format!("同步星标状态到服务器失败: {e:#}"))?;

    state
        .db
        .set_message_flagged(message_id, is_flagged)
        .map_err(|e| format!("更新本地星标状态失败: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn send_email(
    state: State<'_, AppState>,
    input: SendEmailInput,
) -> Result<String, String> {
    let account = state
        .db
        .get_account(&input.account_id)
        .map_err(|e| format!("查询发件账号失败: {e}"))?
        .ok_or_else(|| "发件账号不存在".to_string())?;

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("读取账号凭据失败: {e:#}"))?;

    let outgoing = smtp::OutgoingEmail {
        to: input.to,
        cc: input.cc,
        bcc: input.bcc,
        subject: input.subject,
        text_plain: input.text_plain,
        text_html: input.text_html,
        in_reply_to: input.in_reply_to,
        references: input.references,
        attachment_paths: input.attachment_paths,
    };

    smtp::send_email(&account, &credential, &outgoing, Some(&proxy_cfg))
        .await
        .map_err(|e| format!("{e:#}"))?;

    Ok("邮件已成功发送".to_string())
}

// 同一个源目录的移动、删除和同步串行执行。等待锁期间，另一请求可能已处理该邮件。
async fn lock_move_source(
    state: &AppState,
    folder: i64,
    items: &[(i64, u32)],
) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
    let guard = imap::folder_sync_lock(folder).lock_owned().await;
    for &(id, uid) in items {
        if state
            .db
            .get_message_id_by_uid(folder, uid)
            .map_err(|e| e.to_string())?
            != Some(id)
        {
            return Err("源邮件已变更，请刷新列表后重试".into());
        }
    }
    Ok(guard)
}

#[tauri::command]
pub async fn delete_message(
    state: State<'_, AppState>,
    message_id: i64,
    allow_permanent: Option<bool>,
) -> Result<(), String> {
    let meta = state
        .db
        .get_message_meta(message_id)
        .map_err(|e| format!("查询邮件失败: {e}"))?
        .ok_or_else(|| "邮件不存在".to_string())?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    let _guard = lock_move_source(&state, folder_id, &[(message_id, uid)]).await?;
    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;
    let folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询文件夹失败: {e}"))?
        .ok_or_else(|| "所属文件夹不存在".to_string())?;
    // 查询垃圾箱失败时直接中止，绝不静默降级为永久删除
    let trash_folder = state
        .db
        .find_folder_by_role(&account_id, "trash")
        .map_err(|e| format!("查询垃圾箱文件夹失败，已中止删除: {e}"))?
        .map(|f| f.remote_name);

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("{e:#}"))?;

    imap::delete_remote_message(
        &account,
        &credential,
        Some(&proxy_cfg),
        &folder.remote_name,
        folder.uid_validity,
        uid,
        trash_folder.as_deref(),
        allow_permanent.unwrap_or(false),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    state
        .db
        .delete_message_local(message_id)
        .map_err(|e| format!("服务器已完成操作，但更新本地索引失败，请同步后核对: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn move_message(
    state: State<'_, AppState>,
    message_id: i64,
    target_folder_id: i64,
) -> Result<(), String> {
    let meta = state
        .db
        .get_message_meta(message_id)
        .map_err(|e| format!("查询邮件失败: {e}"))?
        .ok_or_else(|| "邮件不存在".to_string())?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    if folder_id == target_folder_id {
        return Ok(());
    }

    let _guard = lock_move_source(&state, folder_id, &[(message_id, uid)]).await?;
    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "所属账号不存在".to_string())?;
    let from_folder = state
        .db
        .get_folder(folder_id)
        .map_err(|e| format!("查询源文件夹失败: {e}"))?
        .ok_or_else(|| "源文件夹不存在".to_string())?;
    let to_folder = state
        .db
        .get_folder(target_folder_id)
        .map_err(|e| format!("查询目标文件夹失败: {e}"))?
        .ok_or_else(|| "目标文件夹不存在".to_string())?;

    if to_folder.account_id != account_id {
        return Err("暂不支持跨账号移动邮件".to_string());
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let credential = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
        .await
        .map_err(|e| format!("{e:#}"))?;
    let rfc_message_id = meta.3;
    imap::move_remote_message(
        &account,
        &credential,
        Some(&proxy_cfg),
        &from_folder.remote_name,
        from_folder.uid_validity,
        &to_folder.remote_name,
        uid,
        rfc_message_id.as_deref(),
    )
    .await
    .map_err(|e| format!("移动邮件失败: {e:#}"))?;

    state
        .db
        .delete_message_local(message_id)
        .map_err(|e| format!("服务器已完成操作，但更新本地索引失败，请同步后核对: {e}"))?;
    Ok(())
}

const DANGEROUS_EXTENSIONS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh",
    "hta", "reg", "lnk", "pif", "dll", "cpl", "jar",
];

#[tauri::command]
pub fn open_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    attachment_id: i64,
) -> Result<(), String> {
    let att = state
        .db
        .get_attachment(attachment_id)
        .map_err(|e| format!("查询附件失败: {e}"))?
        .ok_or_else(|| "附件记录不存在".to_string())?;

    let path_str = att
        .saved_path
        .ok_or_else(|| "附件尚未缓存到本地".to_string())?;

    if att.size >= 0 {
        let meta = std::fs::metadata(&path_str)
            .map_err(|e| format!("读取本地附件缓存失败: {e}"))?;
        if meta.len() != att.size as u64 {
            return Err(format!(
                "本地附件缓存不完整（期望 {} 字节，实际 {} 字节），请重新打开该邮件自动修复后再打开。",
                att.size,
                meta.len()
            ));
        }
    }

    let ext = std::path::Path::new(&att.filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if DANGEROUS_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!(
            "出于安全考虑，禁止直接运行可执行/脚本附件「{}」，请使用右侧「另存为」保存到本地并确认安全后再处理。",
            att.filename
        ));
    }

    app.opener()
        .open_path(&path_str, None::<&str>)
        .map_err(|e| format!("调用系统程序打开附件失败: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn save_attachment_as(
    state: State<'_, AppState>,
    attachment_id: i64,
    destination_path: String,
) -> Result<(), String> {
    let att = state
        .db
        .get_attachment(attachment_id)
        .map_err(|e| format!("查询附件失败: {e}"))?
        .ok_or_else(|| "附件记录不存在".to_string())?;

    let source_path = att
        .saved_path
        .ok_or_else(|| "附件尚未缓存到本地".to_string())?;

    if att.size >= 0 {
        let meta = tokio::fs::metadata(&source_path)
            .await
            .map_err(|e| format!("读取本地附件缓存失败: {e}"))?;
        if meta.len() != att.size as u64 {
            return Err(format!(
                "本地附件缓存不完整（期望 {} 字节，实际 {} 字节），请重新打开该邮件自动修复后再保存。",
                att.size,
                meta.len()
            ));
        }
    }

    tokio::fs::copy(&source_path, &destination_path)
        .await
        .map_err(|e| format!("保存附件失败: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn search_messages(
    state: State<'_, AppState>,
    query: String,
    account_id: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<MessageSummary>, String> {
    state
        .db
        .search_messages(&query, account_id.as_deref(), limit.unwrap_or(100))
        .map_err(|e| format!("搜索邮件失败: {e}"))
}

#[tauri::command]
pub fn list_thread_messages(
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<Vec<ThreadItem>, String> {
    state
        .db
        .list_thread_messages(message_id)
        .map_err(|e| format!("查询往来会话失败: {e}"))
}

#[tauri::command]
pub fn list_all_attachments(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<AttachmentListItem>, String> {
    state
        .db
        .list_all_attachments(limit.unwrap_or(200))
        .map_err(|e| format!("查询附件列表失败: {e}"))
}

#[tauri::command]
pub fn get_latest_popup(
    state: State<'_, AppState>,
) -> Option<crate::core::idle::MailUpdatedPayload> {
    state.latest_popup.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
pub fn open_main_from_popup(
    app: AppHandle,
    message_id: Option<i64>,
    account_id: Option<String>,
) {
    crate::restore_main_window(&app);
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.emit(
            "open-mail-from-popup",
            serde_json::json!({
                "messageId": message_id,
                "accountId": account_id,
            }),
        );
    }
}

#[tauri::command]
pub fn dismiss_popup(app: AppHandle) {
    if let Some(popup) = app.get_webview_window("mail-popup") {
        let _ = popup.hide();
    }
}

#[tauri::command]
pub async fn batch_set_seen(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    is_seen: bool,
) -> Result<usize, String> {
    if message_ids.is_empty() {
        return Ok(0);
    }
    let metas = state
        .db
        .get_messages_meta(&message_ids)
        .map_err(|e| format!("查询邮件失败: {e}"))?;
    if metas.is_empty() {
        return Ok(0);
    }

    // 按 (account_id, folder_id) 分组，先同步到 IMAP 服务器，每组确认成功后再更新本地已读状态
    let mut grouped: HashMap<(String, i64), Vec<(i64, u32)>> = HashMap::new();
    for (mid, aid, fid, uid) in metas {
        grouped.entry((aid, fid)).or_default().push((mid, uid));
    }
    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let mut updated_count = 0usize;

    for ((aid, fid), items) in grouped {
        let account = state
            .db
            .get_account(&aid)
            .map_err(|e| format!("查询账号失败: {e}"))?
            .ok_or_else(|| "所属账号不存在".to_string())?;
        let folder = state
            .db
            .get_folder(fid)
            .map_err(|e| format!("查询文件夹失败: {e}"))?
            .ok_or_else(|| "所属文件夹不存在".to_string())?;
        let cred = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
            .await
            .map_err(|e| {
                if updated_count > 0 {
                    format!("已同步 {updated_count} 封，但读取账号 {} 凭据失败: {e:#}", account.email)
                } else {
                    format!("读取账号 {} 凭据失败: {e:#}", account.email)
                }
            })?;
        let uids: Vec<u32> = items.iter().map(|(_, u)| *u).collect();
        if let Err(e) = imap::update_remote_flags_batch(
            &account,
            &cred,
            Some(&proxy_cfg),
            &folder.remote_name,
            folder.uid_validity,
            &uids,
            "\\Seen",
            is_seen,
        )
        .await
        {
            if updated_count > 0 {
                return Err(format!("已同步 {updated_count} 封，但其余文件夹同步失败: {e:#}"));
            }
            return Err(format!("批量同步已读状态到服务器失败: {e:#}"));
        }
        let group_ids: Vec<i64> = items.into_iter().map(|(mid, _)| mid).collect();
        state
            .db
            .set_messages_seen(&group_ids, is_seen)
            .map_err(|e| format!("更新本地已读状态失败: {e}"))?;
        updated_count += group_ids.len();
    }

    Ok(updated_count)
}

#[tauri::command]
pub async fn mark_all_seen(
    state: State<'_, AppState>,
    scope: String,
    account_id: Option<String>,
    folder_id: Option<i64>,
) -> Result<usize, String> {
    let unread = state
        .db
        .list_unread_for_scope(&scope, account_id.as_deref(), folder_id)
        .map_err(|e| format!("查询未读邮件失败: {e}"))?;
    if unread.is_empty() {
        return Ok(0);
    }
    let ids: Vec<i64> = unread.iter().map(|m| m.0).collect();
    batch_set_seen(state, ids, true).await
}

#[tauri::command]
pub async fn batch_delete_messages(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    allow_permanent: Option<bool>,
) -> Result<usize, String> {
    if message_ids.is_empty() {
        return Ok(0);
    }
    let metas = state
        .db
        .get_messages_meta(&message_ids)
        .map_err(|e| format!("查询邮件失败: {e}"))?;
    if metas.is_empty() {
        return Ok(0);
    }

    let mut grouped: HashMap<(String, i64), Vec<(i64, u32)>> = HashMap::new();
    for (mid, aid, fid, uid) in metas {
        grouped.entry((aid, fid)).or_default().push((mid, uid));
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let allow_perm = allow_permanent.unwrap_or(false);
    let mut deleted_count = 0usize;

    for ((aid, fid), items) in grouped {
        let _guard = lock_move_source(&state, fid, &items).await?;
        let account = state
            .db
            .get_account(&aid)
            .map_err(|e| format!("查询账号失败: {e}"))?
            .ok_or_else(|| "所属账号不存在".to_string())?;
        let folder = state
            .db
            .get_folder(fid)
            .map_err(|e| format!("查询文件夹失败: {e}"))?
            .ok_or_else(|| "所属文件夹不存在".to_string())?;
        let trash_folder = state
            .db
            .find_folder_by_role(&aid, "trash")
            .map_err(|e| format!("查询垃圾箱文件夹失败，已中止删除: {e}"))?
            .map(|f| f.remote_name);
        let cred = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
            .await
            .map_err(|e| format!("{e:#}"))?;
        // 每批确认后即提交对应的本地变更，后续批次失败仍能准确报告进度。
        for items in items.chunks(100) {
            let group_ids: Vec<i64> = items.iter().map(|(mid, _)| *mid).collect();
            let uids: Vec<u32> = items.iter().map(|(_, u)| *u).collect();

            if let Err(e) = imap::delete_remote_messages_batch(
                &account,
                &cred,
                Some(&proxy_cfg),
                &folder.remote_name,
                folder.uid_validity,
                &uids,
                trash_folder.as_deref(),
                allow_perm,
            )
            .await
            {
                if deleted_count > 0 {
                    return Err(format!(
                        "已成功删除 {deleted_count} 封，但后续操作失败: {e:#}"
                    ));
                }
                return Err(format!("{e:#}"));
            }

            state
                .db
                .delete_messages_local(&group_ids)
                .map_err(|e| format!("服务器已完成操作，但更新本地索引失败，请同步后核对: {e}"))?;
            deleted_count += group_ids.len();
        }
    }

    Ok(deleted_count)
}

#[tauri::command]
pub async fn batch_move_messages(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    target_folder_id: i64,
) -> Result<usize, String> {
    if message_ids.is_empty() {
        return Ok(0);
    }
    let to_folder = state
        .db
        .get_folder(target_folder_id)
        .map_err(|e| format!("查询目标文件夹失败: {e}"))?
        .ok_or_else(|| "目标文件夹不存在".to_string())?;

    let metas = state
        .db
        .get_messages_meta(&message_ids)
        .map_err(|e| format!("查询邮件失败: {e}"))?;

    let mut grouped: HashMap<(String, i64), Vec<(i64, u32)>> = HashMap::new();
    for (mid, aid, fid, uid) in metas {
        if aid != to_folder.account_id {
            return Err("批量移动仅支持同一账号内的邮件".to_string());
        }
        if fid == target_folder_id {
            continue;
        }
        grouped.entry((aid, fid)).or_default().push((mid, uid));
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let mut moved_count = 0usize;
    for ((aid, fid), items) in grouped {
        let _guard = lock_move_source(&state, fid, &items).await?;
        let account = state
            .db
            .get_account(&aid)
            .map_err(|e| format!("查询账号失败: {e}"))?
            .ok_or_else(|| "所属账号不存在".to_string())?;
        let from_folder = state
            .db
            .get_folder(fid)
            .map_err(|e| format!("查询源文件夹失败: {e}"))?
            .ok_or_else(|| "源文件夹不存在".to_string())?;
        let cred = oauth::resolve_credential(&state.db, &account, &proxy_cfg)
            .await
            .map_err(|e| format!("{e:#}"))?;
        // 每批确认后即提交对应的本地变更，后续批次失败仍能准确报告进度。
        for items in items.chunks(100) {
            let group_ids: Vec<i64> = items.iter().map(|(mid, _)| *mid).collect();
            let uids: Vec<u32> = items.iter().map(|(_, u)| *u).collect();

            let rfc_ids = state
                .db
                .get_messages_rfc_ids(&group_ids)
                .map_err(|e| format!("查询邮件标识失败: {e}"))?;
            if let Err(e) = imap::move_remote_messages_batch(
                &account,
                &cred,
                Some(&proxy_cfg),
                &from_folder.remote_name,
                from_folder.uid_validity,
                &to_folder.remote_name,
                &uids,
                Some(&rfc_ids),
            )
            .await
            {
                if moved_count > 0 {
                    return Err(format!(
                        "已成功移动 {moved_count} 封，但后续操作失败: {e:#}"
                    ));
                }
                return Err(format!("批量移动邮件失败: {e:#}"));
            }

            state
                .db
                .delete_messages_local(&group_ids)
                .map_err(|e| format!("服务器已完成操作，但更新本地索引失败，请同步后核对: {e}"))?;
            moved_count += group_ids.len();
        }
    }

    Ok(moved_count)
}

#[tauri::command]
pub fn save_draft(state: State<'_, AppState>, input: SaveDraftInput) -> Result<LocalDraft, String> {
    let _guard = DRAFT_FILES
        .try_read()
        .map_err(|_| "缓存正在清理，请稍后重新保存草稿".to_string())?;
    for path in input.attachments.iter().map(std::path::Path::new) {
        if path.starts_with(&state.cache_dir) && !path.is_file() {
            return Err("转发附件已不可用，请重新打开原邮件或移除失效附件后再保存".into());
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let id = input
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let draft = LocalDraft {
        id,
        account_id: input.account_id,
        mode: if input.mode.trim().is_empty() {
            "new".to_string()
        } else {
            input.mode
        },
        to_text: input.to_text,
        cc_text: input.cc_text,
        bcc_text: input.bcc_text,
        subject: input.subject,
        body_html: input.body_html,
        body_plain: input.body_plain,
        attachments: input.attachments,
        quoted_html: input.quoted_html,
        quoted_plain: input.quoted_plain,
        quoted_meta_json: input.quoted_meta_json,
        in_reply_to: input.in_reply_to,
        references_header: input.references_header,
        updated_at: now,
    };
    state
        .db
        .save_draft(&draft)
        .map_err(|e| format!("保存草稿失败: {e}"))?;
    Ok(draft)
}

#[tauri::command]
pub fn list_drafts(state: State<'_, AppState>) -> Result<Vec<LocalDraft>, String> {
    state
        .db
        .list_drafts()
        .map_err(|e| format!("读取本地草稿失败: {e}"))
}

#[tauri::command]
pub fn delete_draft(state: State<'_, AppState>, draft_id: String) -> Result<(), String> {
    state
        .db
        .delete_draft(&draft_id)
        .map_err(|e| format!("删除草稿失败: {e}"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub total_bytes: u64,
    pub file_count: u64,
    pub remaining_bytes: u64,
    pub remaining_file_count: u64,
    pub protected_file_count: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPreferences {
    pub autostart: bool,
    pub notify_popup_enabled: bool,
    #[serde(default = "default_sync_interval_secs")]
    pub sync_interval_secs: u64,
}

fn default_sync_interval_secs() -> u64 {
    20
}

#[tauri::command]
pub async fn reauthorize_oauth_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<String, String> {
    let account = state
        .db
        .get_account(&account_id)
        .map_err(|e| format!("查询账号失败: {e}"))?
        .ok_or_else(|| "账号不存在".to_string())?;
    if account.auth_type != "oauth2" {
        return Err("仅 OAuth2 授权账号支持浏览器重新授权".to_string());
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let oauth_cfg = oauth::load_oauth_settings(&state.db);
    let token_bundle = oauth::authorize_in_browser(
        &app,
        &account.provider_id,
        &oauth_cfg,
        &account.email,
        &proxy_cfg,
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    // 先用新令牌验证 IMAP 登录通过再覆盖凭据，保留全部本地邮件缓存
    let mut session = imap::connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        &token_bundle.access_token,
        "oauth2",
        Some(&proxy_cfg),
    )
    .await
    .map_err(|e| format!("新 OAuth2 令牌登录验证失败: {e:#}"))?;
    let _ = session.logout().await;

    oauth::save_token_bundle(&account.id, &token_bundle)
        .map_err(|e| format!("保存新 OAuth2 令牌失败: {e:#}"))?;

    state.idle_manager.stop_for_account(&account.id);
    state
        .idle_manager
        .start_for_account(app, account.id.clone());

    Ok(format!("已为 {} 更新 OAuth2 授权令牌", account.email))
}

#[tauri::command]
pub fn list_contacts(
    state: State<'_, AppState>,
    query: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<ContactSuggestion>, String> {
    state
        .db
        .list_contacts(query.as_deref().unwrap_or(""), limit.unwrap_or(12))
        .map_err(|e| format!("查询历史联系人失败: {e}"))
}

fn is_symlink_or_reparse_point(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

fn dir_stats_recursive(dir: &std::path::Path) -> (u64, u64) {
    let mut total_bytes = 0u64;
    let mut file_count = 0u64;
    if is_symlink_or_reparse_point(dir) {
        return (0, 0);
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink_or_reparse_point(&path) {
                continue;
            }
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                if meta.is_file() {
                    total_bytes = total_bytes.saturating_add(meta.len());
                    file_count = file_count.saturating_add(1);
                } else if meta.is_dir() {
                    let (b, c) = dir_stats_recursive(&path);
                    total_bytes = total_bytes.saturating_add(b);
                    file_count = file_count.saturating_add(c);
                }
            }
        }
    }
    (total_bytes, file_count)
}

#[tauri::command]
pub fn get_cache_stats(state: State<'_, AppState>) -> Result<CacheStats, String> {
    let (total_bytes, file_count) = dir_stats_recursive(&state.cache_dir);
    Ok(CacheStats {
        total_bytes,
        file_count,
        remaining_bytes: total_bytes,
        remaining_file_count: file_count,
        protected_file_count: 0,
    })
}

fn draft_file_keys(state: &AppState, exclude: Option<&str>) -> Result<HashSet<String>, String> {
    let drafts = state
        .db
        .list_drafts()
        .map_err(|e| format!("无法读取草稿引用，已停止清理: {e}"))?;
    Ok(drafts
        .into_iter()
        .filter(|d| Some(d.account_id.as_str()) != exclude)
        .flat_map(|d| d.attachments)
        .map(PathBuf::from)
        .filter(|p| p.starts_with(&state.cache_dir))
        .map(|p| normalize_path_key(&p))
        .collect())
}

async fn clean_account_cache(
    state: &AppState,
    account_id: &str,
    protected: HashSet<String>,
) -> Result<(), String> {
    let id = Uuid::parse_str(account_id).map_err(|_| "无效的账号缓存目录".to_string())?;
    let dir = state.cache_dir.join(id.to_string());
    if !dir.exists() {
        return Ok(());
    }
    let root = std::fs::canonicalize(&state.cache_dir).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        if is_symlink_or_reparse_point(&dir) {
            return std::fs::remove_file(&dir)
                .or_else(|_| std::fs::remove_dir(&dir))
                .map_err(|e| format!("无法移除缓存目录链接: {e}"));
        }
        let target = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
        if target.parent() != Some(root.as_path()) {
            return Err("账号缓存路径无效".to_string());
        }
        let retained = remove_dir_contents_preserving(&target, &protected);
        if retained == 0 {
            std::fs::remove_dir(&target).map_err(|e| format!("账号缓存清理未完成: {e}"))?;
        } else if dir_stats_recursive(&target).1 > retained {
            return Err("部分非草稿缓存文件未能删除，请检查文件占用或权限".to_string());
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("清理账号缓存任务异常: {e}"))?
}

#[cfg(test)]
fn remove_dir_contents_best_effort(dir: &std::path::Path) {
    remove_dir_contents_preserving(dir, &std::collections::HashSet::new());
}

fn normalize_path_key(path: &std::path::Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(target_os = "windows")]
    {
        canonical.to_string_lossy().to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        canonical.to_string_lossy().into_owned()
    }
}

fn remove_dir_contents_preserving(
    dir: &std::path::Path,
    protected_files: &std::collections::HashSet<String>,
) -> u64 {
    let mut retained = 0;
    if is_symlink_or_reparse_point(dir) {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        // 遇到符号链接或 Windows 目录联接（Junction），仅移除链接本身，绝不递归进入外部目标目录
        if is_symlink_or_reparse_point(&p) {
            if std::fs::remove_file(&p).is_err() {
                let _ = std::fs::remove_dir(&p);
            }
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            retained += remove_dir_contents_preserving(&p, protected_files);
            let _ = std::fs::remove_dir(&p);
        } else {
            if !protected_files.is_empty() && protected_files.contains(&normalize_path_key(&p)) {
                retained += 1;
                continue;
            }
            let _ = std::fs::remove_file(&p);
        }
    }
    retained
}

#[tauri::command]
pub async fn clear_local_cache(state: State<'_, AppState>) -> Result<CacheStats, String> {
    let _guard = DRAFT_FILES.write().await;
    let protected_files = draft_file_keys(&state, None)?;
    let cache_dir = state.cache_dir.clone();
    let (before, after, protected_file_count) = tokio::task::spawn_blocking(move || {
        let before = dir_stats_recursive(&cache_dir);
        let retained = remove_dir_contents_preserving(&cache_dir, &protected_files);
        (before, dir_stats_recursive(&cache_dir), retained)
    })
    .await
    .map_err(|e| format!("清理缓存任务异常: {e}"))?;
    state
        .db
        .clear_body_cache_records()
        .map_err(|e| format!("重置本地缓存索引失败: {e}"))?;
    Ok(CacheStats {
        total_bytes: before.0.saturating_sub(after.0),
        file_count: before.1.saturating_sub(after.1),
        remaining_bytes: after.0,
        remaining_file_count: after.1,
        protected_file_count,
    })
}

#[cfg(target_os = "windows")]
fn read_windows_autostart() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "HubMail",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
fn read_windows_autostart() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn write_windows_autostart(enabled: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("获取程序路径失败: {e}"))?
            .to_string_lossy()
            .into_owned();
        let quoted = format!("\"{exe}\"");
        let status = std::process::Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "HubMail",
                "/t",
                "REG_SZ",
                "/d",
                &quoted,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("写入开机自启注册表失败: {e}"))?;
        if !status.success() {
            return Err("写入开机自启注册表返回非零状态".to_string());
        }
    } else {
        let _ = std::process::Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "HubMail",
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn write_windows_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[tauri::command]
pub fn get_app_preferences(state: State<'_, AppState>) -> Result<AppPreferences, String> {
    let notify_popup_enabled = state
        .db
        .get_setting("notify_popup_enabled")
        .ok()
        .flatten()
        .map(|v| v != "false")
        .unwrap_or(true);
    let sync_interval_secs = state
        .db
        .get_setting("sync_interval_secs")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u64>().ok())
        .map(|v| v.clamp(15, 120))
        .unwrap_or(20);
    Ok(AppPreferences {
        autostart: read_windows_autostart(),
        notify_popup_enabled,
        sync_interval_secs,
    })
}

#[tauri::command]
pub fn save_app_preferences(
    state: State<'_, AppState>,
    prefs: AppPreferences,
) -> Result<(), String> {
    write_windows_autostart(prefs.autostart)?;
    state
        .db
        .set_setting(
            "notify_popup_enabled",
            if prefs.notify_popup_enabled {
                "true"
            } else {
                "false"
            },
        )
        .map_err(|e| format!("保存提醒设置失败: {e}"))?;
    let clamped_interval = prefs.sync_interval_secs.clamp(15, 120);
    state
        .db
        .set_setting("sync_interval_secs", &clamped_interval.to_string())
        .map_err(|e| format!("保存同步频率失败: {e}"))?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedAccountItem {
    pub email: String,
    pub display_name: String,
    pub provider_id: String,
    pub auth_type: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub use_ssl: bool,
    pub credential: String,
    #[serde(default)]
    pub missing_credential: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedConfigBundle {
    pub version: String,
    pub exported_at: i64,
    pub accounts: Vec<ExportedAccountItem>,
    #[serde(default)]
    pub proxy: Option<proxy::ProxyConfig>,
    #[serde(default)]
    pub oauth: Option<oauth::OAuthClientSettings>,
    #[serde(default)]
    pub missing_credential_emails: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportConfigSummary {
    pub imported_count: usize,
    pub skipped_count: usize,
    pub need_reauth_emails: Vec<String>,
    pub proxy_updated: bool,
    pub oauth_updated: bool,
}

#[tauri::command]
pub fn export_config_bundle(state: State<'_, AppState>) -> Result<ExportedConfigBundle, String> {
    let accounts = state
        .db
        .list_accounts()
        .map_err(|e| format!("读取账号列表失败: {e}"))?;
    let mut exported = Vec::with_capacity(accounts.len());
    let mut missing_credential_emails = Vec::new();
    for acc in accounts {
        let (credential, missing_credential) = match keyring::get_password(&acc.id) {
            Ok(secret) if !secret.trim().is_empty() => (secret, false),
            _ => {
                missing_credential_emails.push(acc.email.clone());
                (String::new(), true)
            }
        };
        exported.push(ExportedAccountItem {
            email: acc.email,
            display_name: acc.display_name,
            provider_id: acc.provider_id,
            auth_type: acc.auth_type,
            imap_host: acc.imap_host,
            imap_port: acc.imap_port,
            smtp_host: acc.smtp_host,
            smtp_port: acc.smtp_port,
            use_ssl: acc.use_ssl,
            credential,
            missing_credential,
        });
    }
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(ExportedConfigBundle {
        version: env!("CARGO_PKG_VERSION").to_string(),
        exported_at: now_ts,
        accounts: exported,
        proxy: Some(proxy::load_proxy_config(&state.db)),
        oauth: Some(oauth::load_oauth_settings(&state.db)),
        missing_credential_emails,
    })
}

#[tauri::command]
pub async fn import_config_bundle(
    app: AppHandle,
    state: State<'_, AppState>,
    bundle: ExportedConfigBundle,
) -> Result<ImportConfigSummary, String> {
    // 1. 先完整校验备份中提供的代理配置，校验失败时直接中止，零副作用
    if let Some(ref proxy_cfg) = bundle.proxy {
        proxy::validate_proxy_config(proxy_cfg)
            .map_err(|e| format!("备份文件中的代理配置无效，已中止导入: {e:#}"))?;
    }

    let existing_emails: std::collections::HashSet<String> = state
        .db
        .list_accounts()
        .map_err(|e| format!("读取现有账号失败: {e}"))?
        .into_iter()
        .map(|a| a.email.to_ascii_lowercase())
        .collect();

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut imported_count = 0usize;
    let mut skipped_count = 0usize;
    let mut need_reauth_emails = Vec::new();
    let mut seen_in_batch: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 2. 先逐个导入账号，避免中途失败时已经篡改现有全局代理/OAuth 配置
    for item in bundle.accounts {
        let email = item.email.trim().to_string();
        let email_lower = email.to_ascii_lowercase();
        if email.is_empty() || item.imap_host.trim().is_empty() || item.smtp_host.trim().is_empty() {
            skipped_count += 1;
            continue;
        }
        if existing_emails.contains(&email_lower) || !seen_in_batch.insert(email_lower) {
            skipped_count += 1;
            continue;
        }
        let account_id = Uuid::new_v4().to_string();
        let display_name = if item.display_name.trim().is_empty() {
            email.clone()
        } else {
            item.display_name.trim().to_string()
        };
        let account = Account {
            id: account_id.clone(),
            email: email.clone(),
            display_name,
            provider_id: if item.provider_id.trim().is_empty() {
                "custom".to_string()
            } else {
                item.provider_id
            },
            auth_type: if item.auth_type == "oauth2" {
                "oauth2".to_string()
            } else {
                "password".to_string()
            },
            imap_host: item.imap_host.trim().to_string(),
            imap_port: item.imap_port,
            smtp_host: item.smtp_host.trim().to_string(),
            smtp_port: item.smtp_port,
            // 导入账号同样强制启用 TLS/STARTTLS，禁止明文投递凭据与邮件
            use_ssl: true,
            sort_order: 0,
            created_at: now_ts,
        };
        let has_credential = !item.credential.trim().is_empty();
        if has_credential {
            keyring::save_password(&account_id, &item.credential).map_err(|e| {
                format!(
                    "写入账号 {} 凭据失败（此前已成功导入 {} 个账号，全局代理与 OAuth 配置未改动）: {e:#}",
                    account.email, imported_count
                )
            })?;
        } else {
            need_reauth_emails.push(email.clone());
        }
        if let Err(e) = state.db.insert_account(&account) {
            if has_credential {
                let _ = keyring::delete_password(&account_id);
            }
            return Err(format!(
                "导入账号 {} 失败（此前已成功导入 {} 个账号，全局代理与 OAuth 配置未改动）: {e}",
                account.email, imported_count
            ));
        }
        if has_credential {
            state
                .idle_manager
                .start_for_account(app.clone(), account_id);
        }
        imported_count += 1;
    }

    // 3. 仅当备份中明确包含 proxy / oauth 字段时才更新，缺失字段保持现有配置不变
    let mut proxy_updated = false;
    if let Some(ref proxy_cfg) = bundle.proxy {
        proxy::save_proxy_config(&state.db, proxy_cfg).map_err(|e| {
            format!("账号已导入 {} 个，但恢复代理配置失败: {e:#}", imported_count)
        })?;
        proxy_updated = true;
    }

    let mut oauth_updated = false;
    if let Some(ref oauth_cfg) = bundle.oauth {
        oauth::save_oauth_settings(&state.db, oauth_cfg).map_err(|e| {
            format!("账号已导入 {} 个，但恢复 OAuth 配置失败: {e:#}", imported_count)
        })?;
        oauth_updated = true;
    }

    Ok(ImportConfigSummary {
        imported_count,
        skipped_count,
        need_reauth_emails,
        proxy_updated,
        oauth_updated,
    })
}

const MAX_BACKUP_BYTES: usize = 10 * 1024 * 1024;

fn check_backup_json(content: &str) -> Result<bool, String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("备份文件过大（超过 10 MB）".into());
    }
    let data: serde_json::Value =
        serde_json::from_str(content).map_err(|_| "备份不是有效的 JSON 文件".to_string())?;
    let encrypted = data["format"] == "hubmail-backup-encrypted";
    if encrypted {
        if !["salt", "iv", "ciphertext"]
            .iter()
            .all(|key| data[*key].as_str().is_some_and(|v| !v.is_empty()))
        {
            return Err("加密备份缺少必要字段".into());
        }
    } else if !data["accounts"].is_array() {
        return Err("请选择聚邮导出的配置备份".into());
    }
    Ok(encrypted)
}

// 选择与读写在同一原生命令内完成，不从 WebView 接收文件路径。
async fn pick_backup(
    window: tauri::WebviewWindow,
    save_name: Option<String>,
) -> Result<Option<PathBuf>, String> {
    tokio::task::spawn_blocking(move || {
        let dialog = window
            .dialog()
            .file()
            .set_parent(&window)
            .add_filter("JSON 备份文件", &["json"]);
        let picked = match save_name {
            Some(name) => dialog.set_file_name(name).blocking_save_file(),
            None => dialog.blocking_pick_file(),
        };
        let Some(file) = picked else { return Ok(None) };
        let path = file.into_path().map_err(|_| "请选择本地文件".to_string())?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            || is_symlink_or_reparse_point(&path)
        {
            return Err("请选择普通的 .json 备份文件".into());
        }
        Ok(Some(path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn write_backup_file(
    window: tauri::WebviewWindow,
    date: String,
    content: String,
) -> Result<Option<String>, String> {
    if date.len() != 8 || !date.bytes().all(|c| c.is_ascii_digit()) {
        return Err("备份日期格式无效".into());
    }
    let suffix = if check_backup_json(&content)? {
        ".encrypted"
    } else {
        ""
    };
    let name = format!("hubmail-backup-{date}{suffix}.json");
    let Some(path) = pick_backup(window, Some(name)).await? else {
        return Ok(None);
    };
    let tmp = path.with_file_name(format!(".{}.tmp", Uuid::new_v4()));
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .await
        .map_err(|e| format!("无法创建临时备份: {e}"))?;
    let result = async {
        file.write_all(content.as_bytes()).await?;
        file.sync_all().await?;
        drop(file);
        tokio::fs::rename(&tmp, &path).await
    }
    .await;
    if let Err(err) = result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(format!("备份写入失败: {err}"));
    }
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn read_backup_file(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    use tokio::io::AsyncReadExt;
    let Some(path) = pick_backup(window, None).await? else {
        return Ok(None);
    };
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("打开备份失败: {e}"))?;
    let mut content = String::new();
    file.take(MAX_BACKUP_BYTES as u64 + 1)
        .read_to_string(&mut content)
        .await
        .map_err(|e| format!("读取备份失败: {e}"))?;
    check_backup_json(&content)?;
    Ok(Some(content))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateMessageResult {
    pub translations: Vec<String>,
    pub from_cache: bool,
    pub engine_label: String,
}

#[tauri::command]
pub fn get_translation_settings(
    state: State<'_, AppState>,
) -> Result<translate::TranslationSettings, String> {
    Ok(translate::load_translation_settings(&state.db))
}

#[tauri::command]
pub fn save_translation_settings(
    state: State<'_, AppState>,
    settings: translate::TranslationSettings,
) -> Result<(), String> {
    translate::save_translation_settings(&state.db, &settings)
        .map_err(|e| format!("保存翻译设置失败: {e:#}"))
}

#[tauri::command]
pub async fn translate_message_texts(
    state: State<'_, AppState>,
    message_id: i64,
    texts: Vec<String>,
    force_refresh: Option<bool>,
) -> Result<TranslateMessageResult, String> {
    use sha2::{Digest, Sha256};

    if texts.is_empty() {
        return Ok(TranslateMessageResult {
            translations: vec![],
            from_cache: true,
            engine_label: String::new(),
        });
    }

    let cfg = translate::load_translation_settings(&state.db);
    let engine_key = translate::engine_cache_key(&cfg);
    let engine_label = if cfg.provider == "openai" {
        format!("AI 翻译 ({})", cfg.model.trim())
    } else {
        "免费在线翻译".to_string()
    };

    let joined = serde_json::to_string(&texts).unwrap_or_default();
    let source_hash = format!("{:x}", Sha256::digest(joined.as_bytes()));

    if !force_refresh.unwrap_or(false) {
        if let Ok(Some(cached)) =
            state
                .db
                .get_cached_translation(message_id, &engine_key, &source_hash)
        {
            if cached.len() == texts.len() {
                return Ok(TranslateMessageResult {
                    translations: cached,
                    from_cache: true,
                    engine_label,
                });
            }
        }
    }

    let proxy_cfg = proxy::load_proxy_config(&state.db);
    let translated = translate::translate_texts(&cfg, &proxy_cfg, &texts)
        .await
        .map_err(|e| format!("{e:#}"))?;

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let _ = state.db.save_cached_translation(
        message_id,
        &engine_key,
        &source_hash,
        &translated,
        now_ts,
    );

    Ok(TranslateMessageResult {
        translations: translated,
        from_cache: false,
        engine_label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_dir_contents_does_not_follow_junction_or_symlink() {
        let root = std::env::temp_dir().join(format!("juyou_cache_sym_{}", Uuid::new_v4()));
        let cache_dir = root.join("cache");
        let outside_dir = root.join("outside_secret");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();

        let outside_file = outside_dir.join("keep.txt");
        std::fs::write(&outside_file, b"important").unwrap();
        let cache_file = cache_dir.join("temp.eml");
        std::fs::write(&cache_file, b"cached").unwrap();

        let link_path = cache_dir.join("escape_link");
        #[cfg(target_os = "windows")]
        {
            let status = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link_path.to_string_lossy(),
                    &outside_dir.to_string_lossy(),
                ])
                .status()
                .unwrap();
            assert!(status.success(), "创建测试 Junction 失败");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_dir, &link_path).unwrap();
        }

        // 统计不应把外部目录计入缓存
        let (bytes, files) = dir_stats_recursive(&cache_dir);
        assert_eq!(files, 1);
        assert_eq!(bytes, 6);

        // 清理缓存后：内部文件被删除，链接本身被移除，外部目录及文件完好无损
        remove_dir_contents_best_effort(&cache_dir);
        assert!(!cache_file.exists());
        assert!(!link_path.exists());
        assert!(outside_file.exists());
        assert_eq!(std::fs::read(&outside_file).unwrap(), b"important");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_supported_backup_documents_are_accepted() {
        assert!(check_backup_json(r#"{"version":"0.3.7","accounts":[]}"#).is_ok());
        assert!(check_backup_json(r#"{"format":"hubmail-backup-encrypted"}"#).is_err());
        assert!(check_backup_json(
            r#"{"format":"hubmail-backup-encrypted","salt":"a","iv":"b","ciphertext":"c"}"#
        )
        .unwrap());
        assert!(check_backup_json(r#"{"other":42}"#).is_err());
        assert!(check_backup_json(&" ".repeat(MAX_BACKUP_BYTES + 1)).is_err());
    }

    #[test]
    fn clear_cache_preserves_draft_referenced_attachments() {
        let root = std::env::temp_dir().join(format!("juyou_cache_draft_{}", Uuid::new_v4()));
        let att_dir = root.join("acc1").join("1").join("10").join("1_attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        let keep_file = att_dir.join("1_report.pdf");
        let drop_file = att_dir.join("2_unused.pdf");
        std::fs::write(&keep_file, b"draft-att").unwrap();
        std::fs::write(&drop_file, b"old-cache").unwrap();

        let mut protected = std::collections::HashSet::new();
        protected.insert(normalize_path_key(&keep_file));
        remove_dir_contents_preserving(&root, &protected);

        assert!(keep_file.exists());
        assert!(!drop_file.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
