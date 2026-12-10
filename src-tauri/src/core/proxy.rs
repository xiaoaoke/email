use crate::storage::db::Database;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub enabled: bool,
    pub url: String,
}

pub fn load_proxy_config(db: &Database) -> ProxyConfig {
    let enabled = db
        .get_setting("proxy_enabled")
        .ok()
        .flatten()
        .map(|v| v == "true" || v == "1")
        .unwrap_or(false);
    let url = db
        .get_setting("proxy_url")
        .ok()
        .flatten()
        .unwrap_or_default();
    ProxyConfig { enabled, url }
}

pub fn save_proxy_config(db: &Database, cfg: &ProxyConfig) -> Result<()> {
    db.set_setting("proxy_enabled", if cfg.enabled { "true" } else { "false" })?;
    db.set_setting("proxy_url", cfg.url.trim())?;
    Ok(())
}

pub fn build_http_client(proxy: Option<&ProxyConfig>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(25));
    if let Some(cfg) = proxy {
        if cfg.enabled && !cfg.url.trim().is_empty() {
            let p = reqwest::Proxy::all(cfg.url.trim())
                .with_context(|| format!("代理地址格式无效: {}", cfg.url))?;
            builder = builder.proxy(p);
        }
    }
    builder.build().context("初始化 HTTP 客户端失败")
}

/// 建立目标 TCP 连接：未开启代理时直连，开启代理时自动通过 HTTP CONNECT 或 SOCKS5 隧道建立连接
pub async fn connect_tcp(
    target_host: &str,
    target_port: u16,
    proxy: Option<&ProxyConfig>,
) -> Result<TcpStream> {
    let Some(cfg) = proxy.filter(|p| p.enabled && !p.url.trim().is_empty()) else {
        let addr = format!("{target_host}:{target_port}");
        return timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
            .await
            .context("连接服务器超时")?
            .with_context(|| format!("无法连接到 {addr}"));
    };

    let parsed = Url::parse(cfg.url.trim())
        .with_context(|| format!("代理地址格式错误（示例：http://127.0.0.1:7890 或 socks5://127.0.0.1:7891）: {}", cfg.url))?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let proxy_host = parsed
        .host_str()
        .ok_or_else(|| anyhow!("代理地址缺少主机名"))?;
    let proxy_port = parsed
        .port_or_known_default()
        .ok_or_else(|| anyhow!("代理地址缺少端口号"))?;

    let mut stream = timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((proxy_host, proxy_port)),
    )
    .await
    .context("连接本地代理超时")?
    .with_context(|| format!("无法连接到代理服务器 {proxy_host}:{proxy_port}"))?;

    match scheme.as_str() {
        "http" | "https" => {
            let req = format!(
                "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;

            let mut buf = Vec::with_capacity(512);
            let mut tmp = [0u8; 256];
            loop {
                let n = timeout(CONNECT_TIMEOUT, stream.read(&mut tmp))
                    .await
                    .context("等待 HTTP 代理响应超时")??;
                if n == 0 {
                    return Err(anyhow!("HTTP 代理提前关闭连接"));
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                if buf.len() > 8192 {
                    return Err(anyhow!("HTTP 代理响应头过长"));
                }
            }
            let status_line = String::from_utf8_lossy(&buf)
                .lines()
                .next()
                .unwrap_or_default()
                .to_string();
            if !status_line.contains(" 200 ") {
                return Err(anyhow!("HTTP 代理 CONNECT 失败: {status_line}"));
            }
            Ok(stream)
        }
        "socks5" | "socks5h" => {
            // RFC 1928 无认证握手
            stream.write_all(&[0x05, 0x01, 0x00]).await?;
            let mut resp = [0u8; 2];
            timeout(CONNECT_TIMEOUT, stream.read_exact(&mut resp))
                .await
                .context("SOCKS5 握手超时")??;
            if resp[0] != 0x05 || resp[1] != 0x00 {
                return Err(anyhow!("SOCKS5 代理握手失败（仅支持无密码本地代理）"));
            }

            // 使用 ATYP=0x03（域名）交由代理端做远端 DNS 解析
            let host_bytes = target_host.as_bytes();
            if host_bytes.len() > 255 {
                return Err(anyhow!("目标域名过长"));
            }
            let mut req = Vec::with_capacity(7 + host_bytes.len());
            req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
            req.extend_from_slice(host_bytes);
            req.extend_from_slice(&target_port.to_be_bytes());
            stream.write_all(&req).await?;

            let mut head = [0u8; 4];
            timeout(CONNECT_TIMEOUT, stream.read_exact(&mut head))
                .await
                .context("SOCKS5 连接目标超时")??;
            if head[0] != 0x05 || head[1] != 0x00 {
                return Err(anyhow!("SOCKS5 连接 {target_host}:{target_port} 失败，错误码: {}", head[1]));
            }
            // 读取并丢弃剩余 BND.ADDR + BND.PORT
            match head[3] {
                0x01 => {
                    let mut skip = [0u8; 6];
                    stream.read_exact(&mut skip).await?;
                }
                0x03 => {
                    let mut len_b = [0u8; 1];
                    stream.read_exact(&mut len_b).await?;
                    let mut skip = vec![0u8; len_b[0] as usize + 2];
                    stream.read_exact(&mut skip).await?;
                }
                0x04 => {
                    let mut skip = [0u8; 18];
                    stream.read_exact(&mut skip).await?;
                }
                _ => return Err(anyhow!("SOCKS5 响应地址类型未知")),
            }
            Ok(stream)
        }
        other => Err(anyhow!("不支持的代理协议: {other}（仅支持 http:// 或 socks5://）")),
    }
}
