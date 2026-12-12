use crate::storage::db::Database;
use anyhow::{anyhow, Context, Result};
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// 统一代理传输流：普通 TCP（直连 / HTTP / SOCKS5）或加密 TLS（HTTPS 代理首段隧道）
#[derive(Debug)]
pub enum ProxyStream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for ProxyStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            ProxyStream::Tls(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ProxyStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            ProxyStream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            ProxyStream::Tls(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Plain(s) => Pin::new(s).poll_flush(cx),
            ProxyStream::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            ProxyStream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            ProxyStream::Tls(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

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
    let mut cfg = ProxyConfig { enabled, url };
    // 历史配置即使尚未重新保存，也不能把认证字段交给界面或导出文件。
    if validate_proxy_config(&cfg).is_err() {
        cfg.url.clear();
    }
    cfg
}

/// 启动时清理旧版保存的敏感地址，不静默关闭用户启用的代理。
pub fn clean_legacy_proxy(db: &Database) -> Result<()> {
    if let Some(url) = db.get_setting("proxy_url")? {
        let cfg = ProxyConfig {
            enabled: false,
            url,
        };
        if validate_proxy_config(&cfg).is_err() {
            db.set_setting("proxy_url", "")?;
        }
    }
    Ok(())
}

/// 校验代理配置：开启代理时必须填写有效的 http / https / socks5 / socks5h 地址与端口
pub fn validate_proxy_config(cfg: &ProxyConfig) -> Result<()> {
    let raw = cfg.url.trim();
    if !cfg.enabled && raw.is_empty() {
        return Ok(());
    }
    if raw.is_empty() {
        return Err(anyhow!(
            "已启用本地代理，但代理地址为空（请填写如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7891，或关闭代理开关）"
        ));
    }
    let parsed = Url::parse(raw).context("代理地址格式错误（示例：http://127.0.0.1:7890）")?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "socks5" | "socks5h") {
        return Err(anyhow!(
            "不支持的代理协议（仅支持 http://、https://、socks5:// 或 socks5h://）"
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(anyhow!(
            "出于安全考虑，不允许在代理地址中填写用户名或密码（仅支持无认证本地代理，如 http://127.0.0.1:7890）"
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() || !matches!(parsed.path(), "" | "/")
    {
        return Err(anyhow!(
            "代理地址只需填写协议、主机名和端口，请移除路径和参数"
        ));
    }
    if parsed.host_str().is_none() {
        return Err(anyhow!("代理地址缺少主机名"));
    }
    if parsed.port_or_known_default().is_none() {
        return Err(anyhow!("代理地址缺少端口号"));
    }
    Ok(())
}

pub fn save_proxy_config(db: &Database, cfg: &ProxyConfig) -> Result<()> {
    validate_proxy_config(cfg)?;
    db.set_setting("proxy_enabled", if cfg.enabled { "true" } else { "false" })?;
    db.set_setting("proxy_url", cfg.url.trim())?;
    Ok(())
}

pub fn build_http_client(proxy: Option<&ProxyConfig>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(25));
    if let Some(cfg) = proxy {
        if cfg.enabled {
            validate_proxy_config(cfg)?;
            let p = reqwest::Proxy::all(cfg.url.trim())
                .with_context(|| format!("代理地址格式无效: {}", cfg.url))?;
            builder = builder.proxy(p);
        }
    }
    builder.build().context("初始化 HTTP 客户端失败")
}

async fn http_connect_handshake<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    target_host: &str,
    target_port: u16,
) -> Result<()> {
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
    Ok(())
}

/// 建立目标 TCP 连接：未开启代理时直连，开启代理时严格校验配置并通过 HTTP / HTTPS(TLS) / SOCKS5 隧道建立连接
pub async fn connect_tcp(
    target_host: &str,
    target_port: u16,
    proxy: Option<&ProxyConfig>,
) -> Result<ProxyStream> {
    let Some(cfg) = proxy.filter(|p| p.enabled) else {
        let addr = format!("{target_host}:{target_port}");
        let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
            .await
            .context("连接服务器超时")?
            .with_context(|| format!("无法连接到 {addr}"))?;
        return Ok(ProxyStream::Plain(tcp));
    };

    validate_proxy_config(cfg)?;
    let parsed = Url::parse(cfg.url.trim())?;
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
        "http" => {
            http_connect_handshake(&mut stream, target_host, target_port).await?;
            Ok(ProxyStream::Plain(stream))
        }
        "https" => {
            // 先与 HTTPS 代理服务器完成首段 TLS 握手，再在加密通道内发送 CONNECT
            let mut root_store = rustls::RootCertStore::empty();
            root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let tls_config = rustls::ClientConfig::builder()
                .with_root_certificates(root_store)
                .with_no_client_auth();
            let connector = TlsConnector::from(Arc::new(tls_config));
            let server_name = ServerName::try_from(proxy_host.to_string())
                .map_err(|_| anyhow!("无效的 HTTPS 代理主机名: {proxy_host}"))?;
            let mut tls_stream = timeout(CONNECT_TIMEOUT, connector.connect(server_name, stream))
                .await
                .context("HTTPS 代理 TLS 握手超时")?
                .context("HTTPS 代理 TLS 握手失败")?;
            http_connect_handshake(&mut tls_stream, target_host, target_port).await?;
            Ok(ProxyStream::Tls(Box::new(tls_stream)))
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
            Ok(ProxyStream::Plain(stream))
        }
        other => Err(anyhow!("不支持的代理协议: {other}（仅支持 http://、https:// 或 socks5://）")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_proxy_does_not_persist_or_export_credentials() {
        let db = Database::open(std::path::Path::new(":memory:")).unwrap();
        for url in [
            "http://a:test@127.0.0.1:7890",
            "http://127.0.0.1:7890/?token=test",
        ] {
            let cfg = ProxyConfig {
                enabled: false,
                url: url.into(),
            };
            assert!(save_proxy_config(&db, &cfg).is_err());
            db.set_setting("proxy_url", url).unwrap();
            assert!(load_proxy_config(&db).url.is_empty());
            clean_legacy_proxy(&db).unwrap();
            assert_eq!(db.get_setting("proxy_url").unwrap().as_deref(), Some(""));
        }
    }

    #[test]
    fn validate_proxy_config_rejects_empty_or_invalid_when_enabled() {
        assert!(validate_proxy_config(&ProxyConfig {
            enabled: false,
            url: String::new(),
        })
        .is_ok());

        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "   ".to_string(),
        })
        .is_err());

        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "ftp://127.0.0.1:21".to_string(),
        })
        .is_err());

        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "http://127.0.0.1:7890".to_string(),
        })
        .is_ok());

        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "https://proxy.example.com:8443".to_string(),
        })
        .is_ok());

        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "socks5://127.0.0.1:7891".to_string(),
        })
        .is_ok());

        // 拒绝带用户名/密码的代理 URL，防止明文凭据落库与导出
        assert!(validate_proxy_config(&ProxyConfig {
            enabled: true,
            url: "http://user:secret@127.0.0.1:7890".to_string(),
        })
        .is_err());
    }
}
