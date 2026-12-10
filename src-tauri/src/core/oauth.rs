use crate::core::{keyring, proxy};
use crate::storage::db::{Account, Database};
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthClientSettings {
    pub google_client_id: String,
    pub google_client_secret: String,
    pub microsoft_client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenBundle {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
    error_description: Option<String>,
}

pub fn load_oauth_settings(db: &Database) -> OAuthClientSettings {
    OAuthClientSettings {
        google_client_id: db
            .get_setting("oauth_google_client_id")
            .ok()
            .flatten()
            .unwrap_or_default(),
        google_client_secret: db
            .get_setting("oauth_google_client_secret")
            .ok()
            .flatten()
            .unwrap_or_default(),
        microsoft_client_id: db
            .get_setting("oauth_microsoft_client_id")
            .ok()
            .flatten()
            .unwrap_or_default(),
    }
}

pub fn save_oauth_settings(db: &Database, cfg: &OAuthClientSettings) -> Result<()> {
    db.set_setting("oauth_google_client_id", cfg.google_client_id.trim())?;
    db.set_setting(
        "oauth_google_client_secret",
        cfg.google_client_secret.trim(),
    )?;
    db.set_setting("oauth_microsoft_client_id", cfg.microsoft_client_id.trim())?;
    Ok(())
}

pub fn save_token_bundle(account_id: &str, bundle: &OAuthTokenBundle) -> Result<()> {
    let serialized = serde_json::to_string(bundle)?;
    keyring::save_password(account_id, &serialized)
}

pub fn load_token_bundle(account_id: &str) -> Result<OAuthTokenBundle> {
    let raw = keyring::get_password(account_id)?;
    serde_json::from_str(&raw).context("解析本地 OAuth2 令牌失败，请重新授权该账号")
}

fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn make_pkce() -> (String, String) {
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

/// 启动本地 Loopback 回调服务，拉起系统浏览器完成 Google / Microsoft OAuth2 PKCE 授权
pub async fn authorize_in_browser(
    app: &AppHandle,
    provider: &str,
    settings: &OAuthClientSettings,
    login_hint: &str,
    proxy_cfg: &proxy::ProxyConfig,
) -> Result<OAuthTokenBundle> {
    let (auth_url, token_url, client_id, client_secret, scope) = match provider {
        "gmail" => {
            if settings.google_client_id.trim().is_empty() {
                return Err(anyhow!(
                    "请先在「网络与 OAuth 设置」中填入 Google OAuth Client ID（或在下方改用 Google 应用专用密码登录）"
                ));
            }
            (
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://oauth2.googleapis.com/token",
                settings.google_client_id.trim().to_string(),
                settings.google_client_secret.trim().to_string(),
                "https://mail.google.com/ openid email",
            )
        }
        "outlook" => {
            if settings.microsoft_client_id.trim().is_empty() {
                return Err(anyhow!(
                    "请先在「网络与 OAuth 设置」中填入 Microsoft Azure 应用的 Client ID（免费注册公共桌面客户端即可）"
                ));
            }
            (
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                settings.microsoft_client_id.trim().to_string(),
                String::new(),
                "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send openid email",
            )
        }
        other => return Err(anyhow!("暂不支持 OAuth2 授权的服务商: {other}")),
    };

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("绑定本地 OAuth2 回调端口失败")?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (code_verifier, code_challenge) = make_pkce();
    let state = Uuid::new_v4().simple().to_string();

    let mut url = Url::parse(auth_url)?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", scope)
            .append_pair("state", &state)
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256");
        if provider == "gmail" {
            q.append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        } else {
            q.append_pair("prompt", "select_account");
        }
        if !login_hint.trim().is_empty() {
            q.append_pair("login_hint", login_hint.trim());
        }
    }

    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .context("拉起系统默认浏览器进行 OAuth2 授权失败")?;

    // 等待浏览器重定向回调（最长 3 分钟）
    let (mut socket, _) = timeout(Duration::from_secs(180), listener.accept())
        .await
        .context("等待浏览器 OAuth2 授权超时（3 分钟）")??;

    let mut req_buf = [0u8; 4096];
    let n = socket.read(&mut req_buf).await?;
    let req_text = String::from_utf8_lossy(&req_buf[..n]);
    let req_path = req_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");

    let callback_url = Url::parse(&format!("http://127.0.0.1:{port}{req_path}"))?;
    let mut code: Option<String> = None;
    let mut returned_state: Option<String> = None;
    let mut oauth_err: Option<String> = None;

    for (k, v) in callback_url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => returned_state = Some(v.into_owned()),
            "error_description" | "error" => {
                if oauth_err.is_none() {
                    oauth_err = Some(v.into_owned());
                }
            }
            _ => {}
        }
    }

    let success_html = if oauth_err.is_none() && code.is_some() {
        "<!doctype html><meta charset=\"utf-8\"><body style=\"font-family:sans-serif;text-align:center;padding:60px;color:#0f172a;\"><h2>授权成功</h2><p style=\"color:#475569;\">请返回 <b>聚邮 HubMail</b> 客户端，您可以关闭此网页标签。</p></body>"
    } else {
        "<!doctype html><meta charset=\"utf-8\"><body style=\"font-family:sans-serif;text-align:center;padding:60px;color:#be123c;\"><h2>授权未完成</h2><p>请返回客户端查看具体原因后重试。</p></body>"
    };
    let http_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        success_html.len(),
        success_html
    );
    let _ = socket.write_all(http_resp.as_bytes()).await;
    let _ = socket.flush().await;

    if let Some(err) = oauth_err {
        return Err(anyhow!("OAuth2 授权被拒绝或失败: {err}"));
    }
    if returned_state.as_deref() != Some(state.as_str()) {
        return Err(anyhow!("OAuth2 状态校验不匹配，请重试"));
    }
    let auth_code = code.ok_or_else(|| anyhow!("回调中缺少授权码 code"))?;

    // 使用 code + code_verifier 换取 access_token / refresh_token
    let client = proxy::build_http_client(Some(proxy_cfg))?;
    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", auth_code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret));
    }

    let resp = client
        .post(token_url)
        .form(&form)
        .send()
        .await
        .context("请求 OAuth2 令牌接口失败（国内网络请检查代理配置）")?;
    let body: TokenEndpointResponse = resp.json().await.context("解析 OAuth2 令牌响应失败")?;
    if let Some(err) = body.error {
        return Err(anyhow!(
            "换取 OAuth2 令牌失败: {err} {}",
            body.error_description.unwrap_or_default()
        ));
    }

    let refresh_token = body.refresh_token.unwrap_or_default();
    let expires_in = body.expires_in.unwrap_or(3600);
    Ok(OAuthTokenBundle {
        access_token: body.access_token,
        refresh_token,
        expires_at: now_ts() + expires_in,
    })
}

/// 获取可用的有效凭据：密码账号返回密码；OAuth2 账号自动检查过期并静默刷新 access_token
pub async fn resolve_credential(
    db: &Database,
    account: &Account,
    proxy_cfg: &proxy::ProxyConfig,
) -> Result<String> {
    if account.auth_type != "oauth2" {
        return keyring::get_password(&account.id);
    }

    let mut bundle = load_token_bundle(&account.id)?;
    if bundle.expires_at > now_ts() + 120 && !bundle.access_token.is_empty() {
        return Ok(bundle.access_token);
    }

    if bundle.refresh_token.is_empty() {
        return Err(anyhow!("OAuth2 令牌已过期且无刷新令牌，请删除后重新授权登录"));
    }

    let settings = load_oauth_settings(db);
    let (token_url, client_id, client_secret) = match account.provider_id.as_str() {
        "gmail" => (
            "https://oauth2.googleapis.com/token",
            settings.google_client_id.trim().to_string(),
            settings.google_client_secret.trim().to_string(),
        ),
        "outlook" => (
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            settings.microsoft_client_id.trim().to_string(),
            String::new(),
        ),
        other => return Err(anyhow!("未知的 OAuth2 服务商: {other}")),
    };

    let client = proxy::build_http_client(Some(proxy_cfg))?;
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", bundle.refresh_token.clone()),
        ("client_id", client_id),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret));
    }

    let resp = client
        .post(token_url)
        .form(&form)
        .send()
        .await
        .context("自动刷新 OAuth2 令牌失败（请检查网络连接或代理）")?;
    let body: TokenEndpointResponse = resp.json().await.context("解析刷新令牌响应失败")?;
    if let Some(err) = body.error {
        return Err(anyhow!(
            "刷新 OAuth2 令牌失败: {err} {}",
            body.error_description.unwrap_or_default()
        ));
    }

    bundle.access_token = body.access_token;
    if let Some(new_rt) = body.refresh_token {
        if !new_rt.is_empty() {
            bundle.refresh_token = new_rt;
        }
    }
    bundle.expires_at = now_ts() + body.expires_in.unwrap_or(3600);
    save_token_bundle(&account.id, &bundle)?;

    Ok(bundle.access_token)
}
