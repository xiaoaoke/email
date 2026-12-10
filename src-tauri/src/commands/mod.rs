use crate::core::{imap, keyring, mime, oauth, providers, proxy, smtp};
use crate::storage::db::{
    Account, AttachmentListItem, Folder, MessageDetail, MessageSummary, ThreadItem,
};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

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
pub struct SendEmailInput {
    pub account_id: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text_plain: String,
    pub text_html: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub attachment_paths: Vec<String>,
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

    if email.is_empty() || imap_host.is_empty() || input.password.is_empty() {
        return Err("请填写完整的邮箱地址、IMAP 服务器和授权码".to_string());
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
    state.idle_manager.stop_for_account(&account_id);
    state
        .db
        .delete_account(&account_id)
        .map_err(|e| format!("删除账号失败: {e}"))?;
    let _ = keyring::delete_password(&account_id);
    let account_cache = state.cache_dir.join(&account_id);
    if account_cache.exists() {
        let _ = tokio::fs::remove_dir_all(&account_cache).await;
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
            match imap::sync_folder_headers(&mut session, &folder).await {
                Ok(sync_res) => {
                    if let Ok(count) = state.db.commit_synced_headers(
                        &account.id,
                        folder.id,
                        sync_res.uid_validity,
                        sync_res.reset_folder,
                        sync_res.new_last_uid,
                        &sync_res.headers,
                    ) {
                        synced_folders += 1;
                        new_messages += count;
                    }
                    // 轻量同步最近已有邮件的已读/星标标志（保持多端状态一致）
                    if !sync_res.reset_folder {
                        if let Ok(Some((min_uid, max_uid, _))) =
                            state.db.get_folder_uid_bounds(folder.id)
                        {
                            let flag_min = max_uid.saturating_sub(120).max(min_uid);
                            if let Ok(flags) = imap::fetch_recent_flags(
                                &mut session,
                                &folder.remote_name,
                                flag_min,
                                max_uid,
                            )
                            .await
                            {
                                let _ = state.db.sync_remote_flags(folder.id, &flags);
                            }
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("{} [{}]: {e:#}", account.email, folder.name));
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
        min_uid,
        limit.unwrap_or(50),
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    let _ = session.logout().await;

    let inserted = state
        .db
        .insert_older_headers(&account.id, folder_id, &older_headers)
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
    let (
        account_id,
        folder_id,
        uid,
        rfc_message_id,
        subject,
        from_name,
        from_addr,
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

    let msg_cache_dir = state
        .cache_dir
        .join(&account_id)
        .join(folder_id.to_string());
    let eml_path = cached_eml
        .map(PathBuf::from)
        .unwrap_or_else(|| msg_cache_dir.join(format!("{uid}.eml")));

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
    if !was_body_fetched || downloaded_now {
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
            let acc_clone = account.clone();
            let proxy_clone = proxy_cfg.clone();
            tokio::spawn(async move {
                let _ = imap::update_remote_flag(
                    &acc_clone,
                    &credential,
                    Some(&proxy_clone),
                    &remote_folder,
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

    let to: Vec<String> = serde_json::from_str(&to_json).unwrap_or_default();
    let cc: Vec<String> = serde_json::from_str(&cc_json).unwrap_or_default();

    Ok(MessageDetail {
        id: message_id,
        account_id,
        folder_id,
        uid,
        message_id: rfc_message_id,
        subject,
        from_name,
        from_addr,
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

    state
        .db
        .set_message_seen(message_id, is_seen)
        .map_err(|e| format!("更新已读状态失败: {e}"))?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    let proxy_cfg = proxy::load_proxy_config(&state.db);
    if let (Ok(Some(account)), Ok(Some(folder))) = (
        state.db.get_account(&account_id),
        state.db.get_folder(folder_id),
    ) {
        if let Ok(credential) = oauth::resolve_credential(&state.db, &account, &proxy_cfg).await {
            tokio::spawn(async move {
                let _ = imap::update_remote_flag(
                    &account,
                    &credential,
                    Some(&proxy_cfg),
                    &folder.remote_name,
                    uid,
                    "\\Seen",
                    is_seen,
                )
                .await;
            });
        }
    }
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

    state
        .db
        .set_message_flagged(message_id, is_flagged)
        .map_err(|e| format!("更新星标状态失败: {e}"))?;

    let (account_id, folder_id, uid) = (meta.0, meta.1, meta.2);
    let proxy_cfg = proxy::load_proxy_config(&state.db);
    if let (Ok(Some(account)), Ok(Some(folder))) = (
        state.db.get_account(&account_id),
        state.db.get_folder(folder_id),
    ) {
        if let Ok(credential) = oauth::resolve_credential(&state.db, &account, &proxy_cfg).await {
            tokio::spawn(async move {
                let _ = imap::update_remote_flag(
                    &account,
                    &credential,
                    Some(&proxy_cfg),
                    &folder.remote_name,
                    uid,
                    "\\Flagged",
                    is_flagged,
                )
                .await;
            });
        }
    }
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
        subject: input.subject,
        text_plain: input.text_plain,
        text_html: input.text_html,
        in_reply_to: input.in_reply_to,
        references: input.references,
        attachment_paths: input.attachment_paths,
    };

    smtp::send_email(&account, &credential, &outgoing)
        .await
        .map_err(|e| format!("{e:#}"))?;

    Ok("邮件已成功发送".to_string())
}

#[tauri::command]
pub async fn delete_message(
    state: State<'_, AppState>,
    message_id: i64,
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
    let trash_folder = state
        .db
        .find_folder_by_role(&account_id, "trash")
        .ok()
        .flatten()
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
        uid,
        trash_folder.as_deref(),
    )
    .await
    .map_err(|e| format!("同步删除邮件失败: {e:#}"))?;

    let _ = state.db.delete_message_local(message_id);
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
    imap::move_remote_message(
        &account,
        &credential,
        Some(&proxy_cfg),
        &from_folder.remote_name,
        &to_folder.remote_name,
        uid,
    )
    .await
    .map_err(|e| format!("移动邮件失败: {e:#}"))?;

    let _ = state.db.delete_message_local(message_id);
    Ok(())
}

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

    let path = att
        .saved_path
        .ok_or_else(|| "附件尚未缓存到本地".to_string())?;

    app.opener()
        .open_path(&path, None::<&str>)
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
pub fn open_main_from_popup(app: AppHandle) {
    crate::restore_main_window(&app);
}

#[tauri::command]
pub fn dismiss_popup(app: AppHandle) {
    if let Some(popup) = app.get_webview_window("mail-popup") {
        let _ = popup.hide();
    }
}
