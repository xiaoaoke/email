use crate::core::{mime, proxy};
use crate::storage::db::{Account, Folder, NewMessageHeader};
use anyhow::{anyhow, Context, Result};
use async_imap::types::Flag;
use async_imap::{Authenticator, Session};
use base64::Engine;
use futures::TryStreamExt;
use rustls::pki_types::ServerName;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

pub type ImapSession = Session<TlsStream<proxy::ProxyStream>>;

static FOLDER_SYNC_LOCKS: OnceLock<Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();

type MoveCopyKey = (String, String, u32, u32, String);
static COPIED_MOVE_TRACKER: OnceLock<Mutex<HashSet<MoveCopyKey>>> = OnceLock::new();

fn mark_move_copied(
    account_id: &str,
    from_folder: &str,
    uid_validity: u32,
    uids: &[u32],
    to_folder: &str,
) {
    let set = COPIED_MOVE_TRACKER.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    for &uid in uids {
        guard.insert((
            account_id.to_string(),
            from_folder.to_string(),
            uid_validity,
            uid,
            to_folder.to_string(),
        ));
    }
}

#[cfg(test)]
fn is_move_copied(
    account_id: &str,
    from_folder: &str,
    uid_validity: u32,
    uid: u32,
    to_folder: &str,
) -> bool {
    let set = COPIED_MOVE_TRACKER.get_or_init(|| Mutex::new(HashSet::new()));
    let guard = set.lock().unwrap_or_else(|e| e.into_inner());
    guard.contains(&(
        account_id.to_string(),
        from_folder.to_string(),
        uid_validity,
        uid,
        to_folder.to_string(),
    ))
}

fn clear_move_copied(
    account_id: &str,
    from_folder: &str,
    uid_validity: u32,
    uids: &[u32],
    to_folder: &str,
) {
    let set = COPIED_MOVE_TRACKER.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    for &uid in uids {
        guard.remove(&(
            account_id.to_string(),
            from_folder.to_string(),
            uid_validity,
            uid,
            to_folder.to_string(),
        ));
    }
}

/// 按 folder_id 串行协调后台 IDLE 与手动同步任务，防止并发写回导致代次或游标倒退
pub fn folder_sync_lock(folder_id: i64) -> Arc<tokio::sync::Mutex<()>> {
    let map = FOLDER_SYNC_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(folder_id)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// 严格校验 tagged OK 的 UID STORE（规避 async-imap 0.10.4 stream 对 NO 响应静默结束的缺陷）
async fn uid_store_checked(session: &mut ImapSession, uid_set: &str, cmd: &str) -> Result<()> {
    let raw_cmd = format!("UID STORE {uid_set} {cmd}");
    session
        .run_command_and_check_ok(&raw_cmd)
        .await
        .with_context(|| format!("服务端拒绝执行标志更新 ({raw_cmd})"))?;
    Ok(())
}

/// 严格校验 tagged OK 的 UID EXPUNGE（规避 async-imap 0.10.4 stream 对 NO 响应静默结束的缺陷）
async fn uid_expunge_checked(session: &mut ImapSession, uid_set: &str) -> Result<()> {
    let raw_cmd = format!("UID EXPUNGE {uid_set}");
    session
        .run_command_and_check_ok(&raw_cmd)
        .await
        .context("邮件已标记删除，但服务器拒绝或不支持 UID EXPUNGE 彻底清除，请刷新后确认")?;
    Ok(())
}

struct XOAuth2Authenticator {
    user: String,
    access_token: String,
}

impl Authenticator for XOAuth2Authenticator {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        format!(
            "user={}\x01auth=Bearer {}\x01\x01",
            self.user, self.access_token
        )
    }
}

#[derive(Debug, Clone)]
pub struct RemoteFolder {
    pub display_name: String,
    pub remote_name: String,
    pub role: String,
}

#[derive(Debug)]
pub struct SyncFolderResult {
    pub uid_validity: u32,
    pub reset_folder: bool,
    pub new_last_uid: u32,
    pub headers: Vec<NewMessageHeader>,
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const INITIAL_FETCH_LIMIT: u32 = 80;

pub async fn connect_and_login(
    imap_host: &str,
    imap_port: u16,
    email: &str,
    credential: &str,
    auth_type: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
) -> Result<ImapSession> {
    let tcp = proxy::connect_tcp(imap_host, imap_port, proxy_cfg).await?;

    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let tls_config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth();

    let connector = TlsConnector::from(Arc::new(tls_config));
    let server_name = ServerName::try_from(imap_host.to_string())
        .map_err(|_| anyhow!("无效的服务器域名: {imap_host}"))?;

    let tls_stream = timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
        .await
        .context("TLS 握手超时")?
        .context("TLS 握手失败")?;

    let client = async_imap::Client::new(tls_stream);
    let mut session = if auth_type == "oauth2" {
        let auth = XOAuth2Authenticator {
            user: email.to_string(),
            access_token: credential.to_string(),
        };
        timeout(CONNECT_TIMEOUT, client.authenticate("XOAUTH2", auth))
            .await
            .context("IMAP OAuth2 登录超时")?
            .map_err(|(err, _)| anyhow!("IMAP OAuth2 鉴权失败: {err}"))?
    } else {
        timeout(CONNECT_TIMEOUT, client.login(email, credential))
            .await
            .context("IMAP 登录超时")?
            .map_err(|(err, _)| anyhow!("IMAP 登录失败，请检查邮箱地址与授权码: {err}"))?
    };

    // 网易 163/126/Yeah 邮箱要求发送 RFC 2971 IMAP ID 命令，否则可能触发 Unsafe Login
    if should_send_imap_id(imap_host, email) {
        let _ = session
            .run_command_and_check_ok(
                r#"ID ("name" "HubMail" "version" "0.1.0" "vendor" "HubMail")"#,
            )
            .await;
    }

    Ok(session)
}

pub async fn test_connection(
    imap_host: &str,
    imap_port: u16,
    email: &str,
    credential: &str,
    auth_type: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
) -> Result<()> {
    let mut session =
        connect_and_login(imap_host, imap_port, email, credential, auth_type, proxy_cfg).await?;
    let _ = session.logout().await;
    Ok(())
}

pub async fn fetch_remote_folders(session: &mut ImapSession) -> Result<Vec<RemoteFolder>> {
    let mut stream = session
        .list(Some(""), Some("*"))
        .await
        .context("拉取邮箱文件夹列表失败")?;

    let mut result = Vec::new();
    while let Some(name) = stream.try_next().await? {
        let remote_name = name.name().to_string();
        let decoded = decode_imap_utf7(&remote_name);
        let role = infer_folder_role(name.attributes(), &remote_name, &decoded);
        let display_name = localized_folder_name(&role, &decoded);

        result.push(RemoteFolder {
            display_name,
            remote_name,
            role,
        });
    }

    if result.is_empty() {
        result.push(RemoteFolder {
            display_name: "收件箱".to_string(),
            remote_name: "INBOX".to_string(),
            role: "inbox".to_string(),
        });
    }

    Ok(result)
}

pub async fn sync_folder_headers(
    session: &mut ImapSession,
    folder: &Folder,
) -> Result<SyncFolderResult> {
    let mailbox = session
        .select(&folder.remote_name)
        .await
        .with_context(|| format!("选择文件夹失败: {}", folder.remote_name))?;

    let server_uid_validity = mailbox.uid_validity.unwrap_or(0);
    let server_uid_next = mailbox.uid_next.unwrap_or(1);
    let exists = mailbox.exists;

    let reset_folder =
        folder.uid_validity != 0 && server_uid_validity != 0 && folder.uid_validity != server_uid_validity;
    let last_synced_uid = if reset_folder { 0 } else { folder.last_synced_uid };

    if exists == 0 {
        return Ok(SyncFolderResult {
            uid_validity: server_uid_validity,
            reset_folder,
            new_last_uid: last_synced_uid,
            headers: vec![],
        });
    }

    let query = "(UID FLAGS BODY.PEEK[HEADER])";
    let mut headers = Vec::new();
    let mut max_uid = last_synced_uid;

    if last_synced_uid == 0 {
        // 首次同步：按序列号拉取最新 INITIAL_FETCH_LIMIT 封，避免历史几万封阻塞首屏
        let start_seq = exists.saturating_sub(INITIAL_FETCH_LIMIT - 1).max(1);
        let seq_range = format!("{start_seq}:{exists}");
        let mut fetch_stream = session
            .fetch(&seq_range, query)
            .await
            .context("首次拉取邮件头失败")?;

        while let Some(fetch) = fetch_stream.try_next().await? {
            if let Some(uid) = fetch.uid {
                if uid > max_uid {
                    max_uid = uid;
                }
                let (is_seen, is_flagged) = extract_flags(&fetch);
                if let Some(header_bytes) = fetch.header() {
                    if let Some(meta) =
                        mime::extract_header_meta(uid, is_seen, is_flagged, header_bytes)
                    {
                        headers.push(meta);
                    }
                }
            }
        }
    } else {
        // 增量同步：仅拉取大于 last_synced_uid 的新邮件
        let start_uid = last_synced_uid + 1;
        if server_uid_next > 1 && start_uid >= server_uid_next {
            return Ok(SyncFolderResult {
                uid_validity: server_uid_validity,
                reset_folder: false,
                new_last_uid: last_synced_uid,
                headers: vec![],
            });
        }

        let uid_range = format!("{start_uid}:*");
        let mut fetch_stream = session
            .uid_fetch(&uid_range, query)
            .await
            .context("增量拉取邮件头失败")?;

        while let Some(fetch) = fetch_stream.try_next().await? {
            let uid = match fetch.uid {
                Some(u) if u >= start_uid => u,
                _ => continue,
            };
            if uid > max_uid {
                max_uid = uid;
            }
            let (is_seen, is_flagged) = extract_flags(&fetch);
            if let Some(header_bytes) = fetch.header() {
                if let Some(meta) =
                    mime::extract_header_meta(uid, is_seen, is_flagged, header_bytes)
                {
                    headers.push(meta);
                }
            }
        }
    }

    Ok(SyncFolderResult {
        uid_validity: server_uid_validity,
        reset_folder,
        new_last_uid: max_uid,
        headers,
    })
}

/// 轻量刷新最近已有邮件的远端已读/星标标志（操作前严格校验 UIDVALIDITY，并显式校验服务端 tagged OK）
pub async fn fetch_recent_flags(
    session: &mut ImapSession,
    remote_folder: &str,
    expected_uid_validity: u32,
    min_uid: u32,
    max_uid: u32,
) -> Result<Vec<(u32, bool, bool)>> {
    if min_uid == 0 || max_uid < min_uid {
        return Ok(vec![]);
    }
    select_and_verify_uid_validity(session, remote_folder, expected_uid_validity).await?;
    // 显式读取响应并校验 tagged OK，确保服务端返回 NO/BAD 或断线时直接报错，绝不把拒绝响应当成空集清空本地
    let cmd = format!("UID FETCH {min_uid}:{max_uid} (UID FLAGS)");
    let req_id = session
        .run_command(&cmd)
        .await
        .with_context(|| format!("发送标志查询命令失败 ({cmd})"))?;

    let mut result = Vec::new();
    loop {
        let resp_data = match session.read_response().await {
            Some(Ok(data)) => data,
            Some(Err(e)) => return Err(anyhow!("读取邮件标志响应失败: {e}")),
            None => return Err(anyhow!("查询邮件标志时连接意外断开")),
        };
        match resp_data.parsed() {
            async_imap::imap_proto::types::Response::Fetch(_, attrs) => {
                let mut uid: Option<u32> = None;
                let mut is_seen = false;
                let mut is_flagged = false;
                for attr in attrs {
                    match attr {
                        async_imap::imap_proto::types::AttributeValue::Uid(u) => uid = Some(*u),
                        async_imap::imap_proto::types::AttributeValue::Flags(flags) => {
                            for f in flags {
                                let lower = f.to_ascii_lowercase();
                                if lower == "\\seen" {
                                    is_seen = true;
                                } else if lower == "\\flagged" {
                                    is_flagged = true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(u) = uid {
                    result.push((u, is_seen, is_flagged));
                }
            }
            async_imap::imap_proto::types::Response::Done {
                tag,
                status,
                information,
                ..
            } if tag.0 == req_id.0 => match status {
                async_imap::imap_proto::types::Status::Ok => return Ok(result),
                other => {
                    return Err(anyhow!(
                        "服务端拒绝查询邮件标志 ({other:?}): {}",
                        information.as_deref().unwrap_or("")
                    ));
                }
            },
            _ => {}
        }
    }
}

/// 向前加载比本地最早 UID 更早的历史邮件头（每次最多 50 封，操作前校验 UIDVALIDITY）
pub async fn fetch_older_headers(
    session: &mut ImapSession,
    remote_folder: &str,
    expected_uid_validity: u32,
    before_uid: u32,
    limit: usize,
) -> Result<Vec<NewMessageHeader>> {
    if before_uid <= 1 {
        return Ok(vec![]);
    }
    select_and_verify_uid_validity(session, remote_folder, expected_uid_validity).await?;
    let search_query = format!("UID 1:{}", before_uid - 1);
    let uids = session
        .uid_search(&search_query)
        .await
        .context("检索更早历史邮件 UID 失败")?;

    let mut older_uids: Vec<u32> = uids.into_iter().filter(|&u| u < before_uid).collect();
    if older_uids.is_empty() {
        return Ok(vec![]);
    }
    older_uids.sort_unstable();
    let start_idx = older_uids.len().saturating_sub(limit);
    let batch = &older_uids[start_idx..];
    let uid_set = batch
        .iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let mut fetch_stream = session
        .uid_fetch(&uid_set, "(UID FLAGS BODY.PEEK[HEADER])")
        .await
        .context("拉取更早历史邮件头失败")?;

    let mut headers = Vec::new();
    while let Some(fetch) = fetch_stream.try_next().await? {
        if let Some(uid) = fetch.uid {
            let (is_seen, is_flagged) = extract_flags(&fetch);
            if let Some(header_bytes) = fetch.header() {
                if let Some(meta) =
                    mime::extract_header_meta(uid, is_seen, is_flagged, header_bytes)
                {
                    headers.push(meta);
                }
            }
        }
    }
    Ok(headers)
}

async fn select_and_verify_uid_validity(
    session: &mut ImapSession,
    remote_folder: &str,
    expected_uid_validity: u32,
) -> Result<()> {
    let mailbox = session
        .select(remote_folder)
        .await
        .with_context(|| format!("选择文件夹失败: {remote_folder}"))?;
    if expected_uid_validity != 0 {
        if let Some(server_uv) = mailbox.uid_validity {
            if server_uv != expected_uid_validity {
                return Err(anyhow!(
                    "文件夹 {remote_folder} 已在服务端重建（UIDVALIDITY 变更），已中止操作以防误操作，请先点击刷新同步"
                ));
            }
        }
    }
    Ok(())
}

pub async fn download_eml_if_needed(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    remote_folder: &str,
    expected_uid_validity: u32,
    uid: u32,
    eml_path: &Path,
) -> Result<()> {
    if eml_path.exists() {
        return Ok(());
    }

    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, remote_folder, expected_uid_validity).await?;

    let mut fetch_stream = session
        .uid_fetch(uid.to_string(), "BODY.PEEK[]")
        .await
        .context("拉取完整邮件正文失败")?;

    let mut written = false;
    while let Some(fetch) = fetch_stream.try_next().await? {
        if let Some(body_bytes) = fetch.body() {
            if let Some(parent) = eml_path.parent() {
                fs::create_dir_all(parent).await?;
            }
            // 先写临时文件再原子重命名，避免中断后留下半截损坏缓存
            let tmp_path = eml_path.with_extension("eml.tmp");
            {
                let mut file = File::create(&tmp_path).await?;
                file.write_all(body_bytes).await?;
                file.flush().await?;
            }
            fs::rename(&tmp_path, eml_path).await?;
            written = true;
            break;
        }
    }

    drop(fetch_stream);
    let _ = session.logout().await;

    if !written {
        return Err(anyhow!("服务器未返回 UID={uid} 的邮件内容"));
    }
    Ok(())
}

pub async fn update_remote_flag(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    remote_folder: &str,
    expected_uid_validity: u32,
    uid: u32,
    flag_name: &str,
    add: bool,
) -> Result<()> {
    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, remote_folder, expected_uid_validity).await?;
    let cmd = if add {
        format!("+FLAGS.SILENT ({flag_name})")
    } else {
        format!("-FLAGS.SILENT ({flag_name})")
    };
    uid_store_checked(&mut session, &uid.to_string(), &cmd).await?;
    let _ = session.logout().await;
    Ok(())
}

/// 只读检查目标文件夹当前是否仍存在指定 Message-ID 的邮件（用于回退 COPY 重试时防丢信且防重复副本）
async fn target_folder_has_message_id(
    session: &mut ImapSession,
    to_folder: &str,
    rfc_message_id: &str,
) -> bool {
    let trimmed = rfc_message_id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    if trimmed.is_empty() || trimmed.contains(['"', '\\', '\r', '\n']) {
        return false;
    }
    if session.examine(to_folder).await.is_err() {
        return false;
    }
    let query = format!("HEADER Message-ID \"{trimmed}\"");
    match session.uid_search(&query).await {
        Ok(uids) => !uids.is_empty(),
        Err(_) => false,
    }
}

pub async fn move_remote_message(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    from_folder: &str,
    expected_uid_validity: u32,
    to_folder: &str,
    uid: u32,
    rfc_message_id: Option<&str>,
) -> Result<()> {
    if from_folder == to_folder {
        return Ok(());
    }
    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity).await?;

    let uid_str = uid.to_string();
    // 1. 优先尝试 RFC 6851 原子 UID MOVE（支持时一步到位，零副本零丢信）
    if session.uid_mv(&uid_str, to_folder).await.is_ok() {
        clear_move_copied(
            &account.id,
            from_folder,
            expected_uid_validity,
            &[uid],
            to_folder,
        );
        let _ = session.logout().await;
        return Ok(());
    }

    // 2. 不支持 UID MOVE 时回退 COPY + 删源：若服务端已存在相同 Message-ID 的副本，跳过重复 COPY；
    //    若目标副本已被其他客户端删除（查不到），绝不盲目删源，必须重新 COPY 保底绝不丢信！
    let verified_target_copy = if let Some(mid) = rfc_message_id.filter(|s| !s.trim().is_empty()) {
        let exists = target_folder_has_message_id(&mut session, to_folder, mid).await;
        select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity).await?;
        exists
    } else {
        false
    };

    if !verified_target_copy {
        session
            .uid_copy(&uid_str, to_folder)
            .await
            .with_context(|| format!("复制邮件到目标文件夹 {to_folder} 失败"))?;
        mark_move_copied(
            &account.id,
            from_folder,
            expected_uid_validity,
            &[uid],
            to_folder,
        );
    }

    uid_store_checked(&mut session, &uid_str, "+FLAGS.SILENT (\\Deleted)").await?;
    uid_expunge_checked(&mut session, &uid_str).await?;
    clear_move_copied(
        &account.id,
        from_folder,
        expected_uid_validity,
        &[uid],
        to_folder,
    );

    let _ = session.logout().await;
    Ok(())
}

pub async fn delete_remote_message(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    from_folder: &str,
    expected_uid_validity: u32,
    uid: u32,
    trash_folder: Option<&str>,
    allow_permanent: bool,
) -> Result<()> {
    if let Some(trash) = trash_folder {
        if trash != from_folder {
            return move_remote_message(
                account,
                credential,
                proxy_cfg,
                from_folder,
                expected_uid_validity,
                trash,
                uid,
                None,
            )
            .await;
        }
        if !allow_permanent {
            return Err(anyhow!("PERMANENT_DELETE_CONFIRM_REQUIRED"));
        }
    } else if !allow_permanent {
        return Err(anyhow!("TRASH_NOT_FOUND"));
    }

    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity).await?;

    let uid_str = uid.to_string();
    uid_store_checked(&mut session, &uid_str, "+FLAGS.SILENT (\\Deleted)").await?;
    uid_expunge_checked(&mut session, &uid_str).await?;

    let _ = session.logout().await;
    Ok(())
}

/// 单次 IMAP 会话内批量更新多个 UID 的标志（如 \Seen / \Flagged）
pub async fn update_remote_flags_batch(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    remote_folder: &str,
    expected_uid_validity: u32,
    uids: &[u32],
    flag_name: &str,
    add: bool,
) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, remote_folder, expected_uid_validity).await?;
    let cmd = if add {
        format!("+FLAGS.SILENT ({flag_name})")
    } else {
        format!("-FLAGS.SILENT ({flag_name})")
    };
    for chunk in uids.chunks(100) {
        let uid_set = chunk
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");
        uid_store_checked(&mut session, &uid_set, &cmd).await?;
    }
    let _ = session.logout().await;
    Ok(())
}

/// 单次 IMAP 会话内批量移动多个 UID 到目标文件夹
pub async fn move_remote_messages_batch(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    from_folder: &str,
    expected_uid_validity: u32,
    to_folder: &str,
    uids: &[u32],
    rfc_message_ids: Option<&HashMap<u32, String>>,
) -> Result<()> {
    if uids.is_empty() || from_folder == to_folder {
        return Ok(());
    }
    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity).await?;

    for chunk in uids.chunks(100) {
        let uid_set = chunk
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");

        if session.uid_mv(&uid_set, to_folder).await.is_ok() {
            clear_move_copied(
                &account.id,
                from_folder,
                expected_uid_validity,
                chunk,
                to_folder,
            );
            continue;
        }

        // 不支持 UID MOVE 时，对每封有 Message-ID 的邮件核实目标文件夹是否仍存活副本，确保不丢信且不重复复制
        let mut need_copy = Vec::new();
        let mut switched_folder = false;
        for &uid in chunk {
            let exists_in_target = if let Some(mid) = rfc_message_ids
                .and_then(|m| m.get(&uid))
                .filter(|s| !s.trim().is_empty())
            {
                switched_folder = true;
                target_folder_has_message_id(&mut session, to_folder, mid).await
            } else {
                false
            };
            if !exists_in_target {
                need_copy.push(uid);
            }
        }
        if switched_folder {
            select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity)
                .await?;
        }

        if !need_copy.is_empty() {
            let copy_set = need_copy
                .iter()
                .map(|u| u.to_string())
                .collect::<Vec<_>>()
                .join(",");
            session
                .uid_copy(&copy_set, to_folder)
                .await
                .with_context(|| format!("批量复制邮件到目标文件夹 {to_folder} 失败"))?;
            mark_move_copied(
                &account.id,
                from_folder,
                expected_uid_validity,
                &need_copy,
                to_folder,
            );
        }
        uid_store_checked(&mut session, &uid_set, "+FLAGS.SILENT (\\Deleted)").await?;
        uid_expunge_checked(&mut session, &uid_set).await?;
        clear_move_copied(
            &account.id,
            from_folder,
            expected_uid_validity,
            chunk,
            to_folder,
        );
    }

    let _ = session.logout().await;
    Ok(())
}

/// 单次 IMAP 会话内批量删除多个 UID（有垃圾箱移入垃圾箱，否则按 allow_permanent 决定是否限定 UID 清除）
pub async fn delete_remote_messages_batch(
    account: &Account,
    credential: &str,
    proxy_cfg: Option<&proxy::ProxyConfig>,
    from_folder: &str,
    expected_uid_validity: u32,
    uids: &[u32],
    trash_folder: Option<&str>,
    allow_permanent: bool,
) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    if let Some(trash) = trash_folder {
        if trash != from_folder {
            return move_remote_messages_batch(
                account,
                credential,
                proxy_cfg,
                from_folder,
                expected_uid_validity,
                trash,
                uids,
                None,
            )
            .await;
        }
        if !allow_permanent {
            return Err(anyhow!("PERMANENT_DELETE_CONFIRM_REQUIRED"));
        }
    } else if !allow_permanent {
        return Err(anyhow!("TRASH_NOT_FOUND"));
    }

    let mut session = connect_and_login(
        &account.imap_host,
        account.imap_port,
        &account.email,
        credential,
        &account.auth_type,
        proxy_cfg,
    )
    .await?;
    select_and_verify_uid_validity(&mut session, from_folder, expected_uid_validity).await?;

    for chunk in uids.chunks(100) {
        let uid_set = chunk
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");
        uid_store_checked(&mut session, &uid_set, "+FLAGS.SILENT (\\Deleted)").await?;
        uid_expunge_checked(&mut session, &uid_set).await?;
    }

    let _ = session.logout().await;
    Ok(())
}

fn extract_flags(fetch: &async_imap::types::Fetch) -> (bool, bool) {
    let mut is_seen = false;
    let mut is_flagged = false;
    for flag in fetch.flags() {
        match flag {
            Flag::Seen => is_seen = true,
            Flag::Flagged => is_flagged = true,
            _ => {}
        }
    }
    (is_seen, is_flagged)
}

fn should_send_imap_id(host: &str, email: &str) -> bool {
    let h = host.to_ascii_lowercase();
    let e = email.to_ascii_lowercase();
    h.contains("163.com")
        || h.contains("126.com")
        || h.contains("yeah.net")
        || e.ends_with("@163.com")
        || e.ends_with("@126.com")
        || e.ends_with("@yeah.net")
}

fn infer_role_from_attributes(attrs: &[async_imap::types::NameAttribute<'_>]) -> Option<String> {
    for attr in attrs {
        let token = match attr {
            async_imap::types::NameAttribute::Extension(raw) => raw.to_ascii_lowercase(),
            other => format!("{other:?}").to_ascii_lowercase(),
        };
        let normalized = token.trim_start_matches('\\');
        match normalized {
            "trash" => return Some("trash".to_string()),
            "sent" => return Some("sent".to_string()),
            "drafts" => return Some("drafts".to_string()),
            "junk" => return Some("junk".to_string()),
            _ => {}
        }
    }
    None
}

fn leaf_segment_lower(name: &str) -> String {
    name.rsplit(['/', '.'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase()
}

fn infer_folder_role(
    attrs: &[async_imap::types::NameAttribute<'_>],
    remote_name: &str,
    decoded: &str,
) -> String {
    let lower_full = remote_name.trim().to_ascii_lowercase();
    let leaf_remote = leaf_segment_lower(remote_name);
    let leaf_decoded = leaf_segment_lower(decoded);

    if lower_full == "inbox" || leaf_remote == "inbox" || leaf_decoded == "收件箱" {
        return "inbox".to_string();
    }

    // 优先采用 RFC 6154 Special-Use 服务端属性（如 \Trash / \Sent / \Drafts / \Junk）
    if let Some(role) = infer_role_from_attributes(attrs) {
        return role;
    }

    // 无特殊属性时仅按末级文件夹名精确匹配常见标准名称，避免普通归档目录被误判为垃圾箱
    match (leaf_remote.as_str(), leaf_decoded.as_str()) {
        ("sent" | "sent items" | "sent messages" | "sent mail", _)
        | (_, "已发送" | "发件箱" | "已发送邮件") => "sent".to_string(),
        ("draft" | "drafts", _) | (_, "草稿" | "草稿箱") => "drafts".to_string(),
        ("trash" | "deleted" | "deleted items" | "deleted messages" | "bin", _)
        | (_, "已删除" | "已删除邮件" | "废纸篓" | "垃圾箱") => "trash".to_string(),
        ("junk" | "junk e-mail" | "junk email" | "spam", _)
        | (_, "垃圾邮件" | "广告邮件") => "junk".to_string(),
        _ => "custom".to_string(),
    }
}

fn localized_folder_name(role: &str, decoded: &str) -> String {
    match role {
        "inbox" => "收件箱".to_string(),
        "sent" => "已发送".to_string(),
        "drafts" => "草稿箱".to_string(),
        "trash" => "已删除".to_string(),
        "junk" => "垃圾邮件".to_string(),
        _ => decoded.to_string(),
    }
}

/// 解码 IMAP Modified UTF-7 文件夹名（如 &XfJT0ZAB- -> 已发送）
fn decode_imap_utf7(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'-') {
                let end = i + 1 + rel_end;
                if end == i + 1 {
                    output.push('&');
                } else {
                    let b64_part = &input[i + 1..end].replace(',', "/");
                    let pad = (4 - (b64_part.len() % 4)) % 4;
                    let padded = format!("{b64_part}{}", "=".repeat(pad));
                    if let Ok(decoded_bytes) =
                        base64::engine::general_purpose::STANDARD.decode(padded)
                    {
                        let utf16: Vec<u16> = decoded_bytes
                            .chunks_exact(2)
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        if let Ok(s) = String::from_utf16(&utf16) {
                            output.push_str(&s);
                        } else {
                            output.push_str(&input[i..=end]);
                        }
                    } else {
                        output.push_str(&input[i..=end]);
                    }
                }
                i = end + 1;
                continue;
            }
        }
        output.push(bytes[i] as char);
        i += 1;
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::types::NameAttribute;
    use std::borrow::Cow;

    #[test]
    fn infer_folder_role_prefers_special_use_and_avoids_false_trash() {
        // 普通自定义目录含 trash / deleted 片段不应被误判为垃圾箱
        assert_eq!(
            infer_folder_role(&[], "Archive/Trash Archive", "Archive/Trash Archive"),
            "custom"
        );
        assert_eq!(
            infer_folder_role(&[], "Deleted Projects", "Deleted Projects"),
            "custom"
        );
        // 服务端声明 RFC 6154 \Trash 属性时优先识别为 trash
        let trash_attr = [NameAttribute::Extension(Cow::Borrowed("\\Trash"))];
        assert_eq!(
            infer_folder_role(&trash_attr, "MyCustomBin", "MyCustomBin"),
            "trash"
        );
        // 无属性时仅精确匹配标准名称
        assert_eq!(infer_folder_role(&[], "Deleted Messages", "已删除"), "trash");
        assert_eq!(infer_folder_role(&[], "Trash", "Trash"), "trash");
        assert_eq!(infer_folder_role(&[], "INBOX", "INBOX"), "inbox");
    }

    #[test]
    fn move_copy_tracker_prevents_duplicate_copy_on_retry() {
        let acc = format!("acc-{}", uuid::Uuid::new_v4());
        assert!(!is_move_copied(&acc, "INBOX", 10, 42, "Archive"));
        mark_move_copied(&acc, "INBOX", 10, &[42], "Archive");
        assert!(is_move_copied(&acc, "INBOX", 10, 42, "Archive"));
        // 不同代次或不同目标文件夹不冲突
        assert!(!is_move_copied(&acc, "INBOX", 11, 42, "Archive"));
        assert!(!is_move_copied(&acc, "INBOX", 10, 42, "Trash"));
        clear_move_copied(&acc, "INBOX", 10, &[42], "Archive");
        assert!(!is_move_copied(&acc, "INBOX", 10, 42, "Archive"));
    }
}
