use crate::core::proxy;
use crate::storage::db::Account;
use anyhow::{anyhow, Context, Result};
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use std::path::Path;
use std::time::Duration;
use tokio::fs;
use tokio::net::TcpListener;

fn attachment_name(path: &Path) -> &str {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("attachment");
    let mut folders = path
        .ancestors()
        .skip(1)
        .map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or_default());
    // 兼容旧版 cache/<账号>/<目录>/<代次>/<UID>_attachments/<序号>_<文件名>。
    if folders
        .next()
        .and_then(|s| s.strip_suffix("_attachments"))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some()
        && folders.next().and_then(|n| n.parse::<u32>().ok()).is_some()
        && folders.next().and_then(|n| n.parse::<i64>().ok()).is_some()
        && folders
            .next()
            .and_then(|n| uuid::Uuid::parse_str(n).ok())
            .is_some()
        && folders.next() == Some("cache")
    {
        if let Some((part, original)) = name.split_once('_') {
            if part.parse::<u32>().is_ok_and(|n| n > 0) && !original.is_empty() {
                return original;
            }
        }
    }
    name
}

#[derive(Debug, Clone)]
pub struct OutgoingEmail {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text_plain: String,
    pub text_html: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub attachment_paths: Vec<String>,
}

pub async fn send_email(
    account: &Account,
    password: &str,
    mail: &OutgoingEmail,
    proxy_cfg: Option<&proxy::ProxyConfig>,
) -> Result<()> {
    if mail.to.is_empty() {
        return Err(anyhow!("请至少填写一个收件人地址"));
    }

    let from_mailbox = if account.display_name.trim().is_empty()
        || account.display_name.trim() == account.email.trim()
    {
        account
            .email
            .parse::<Mailbox>()
            .with_context(|| format!("发件人邮箱格式无效: {}", account.email))?
    } else {
        Mailbox::new(
            Some(account.display_name.clone()),
            account
                .email
                .parse()
                .with_context(|| format!("发件人邮箱格式无效: {}", account.email))?,
        )
    };

    let mut builder = Message::builder()
        .from(from_mailbox)
        .subject(&mail.subject);

    for addr in &mail.to {
        let trimmed = addr.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mbox = trimmed
            .parse::<Mailbox>()
            .with_context(|| format!("收件人地址格式无效: {trimmed}"))?;
        builder = builder.to(mbox);
    }

    for addr in &mail.cc {
        let trimmed = addr.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mbox = trimmed
            .parse::<Mailbox>()
            .with_context(|| format!("抄送地址格式无效: {trimmed}"))?;
        builder = builder.cc(mbox);
    }

    for addr in &mail.bcc {
        let trimmed = addr.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mbox = trimmed
            .parse::<Mailbox>()
            .with_context(|| format!("密送地址格式无效: {trimmed}"))?;
        builder = builder.bcc(mbox);
    }

    if let Some(ref reply_to) = mail.in_reply_to {
        if let Some(normalized) = normalize_message_id_token(reply_to) {
            builder = builder.in_reply_to(normalized);
        }
    }

    if let Some(ref refs) = mail.references {
        let mut seen = std::collections::HashSet::new();
        let mut tokens = Vec::new();
        for part in refs.split_whitespace() {
            if let Some(norm) = normalize_message_id_token(part) {
                if seen.insert(norm.clone()) {
                    tokens.push(norm);
                }
            }
        }
        if !tokens.is_empty() {
            builder = builder.references(tokens.join(" "));
        }
    }

    let html_body = mail
        .text_html
        .clone()
        .unwrap_or_else(|| plain_to_basic_html(&mail.text_plain));

    let body_part = MultiPart::alternative_plain_html(mail.text_plain.clone(), html_body);

    let message = if mail.attachment_paths.is_empty() {
        builder
            .multipart(body_part)
            .context("构建邮件报文失败")?
    } else {
        let mut mixed = MultiPart::mixed().multipart(body_part);
        for raw_path in &mail.attachment_paths {
            let path = Path::new(raw_path);
            let filename = attachment_name(path).to_owned();
            let bytes = fs::read(path)
                .await
                .with_context(|| format!("读取附件失败: {raw_path}"))?;
            let mime_str = mime_guess::from_path(path)
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            let content_type = mime_str
                .parse()
                .unwrap_or_else(|_| lettre::message::header::ContentType::TEXT_PLAIN);
            let part: SinglePart = Attachment::new(filename).body(bytes, content_type);
            mixed = mixed.singlepart(part);
        }
        builder.multipart(mixed).context("构建带附件邮件报文失败")?
    };

    let tls_params = TlsParameters::new(account.smtp_host.clone())
        .with_context(|| format!("初始化 SMTP TLS 参数失败: {}", account.smtp_host))?;

    // 465 端口使用隐式 SSL/TLS Wrapper，其余（如 587）强制使用 STARTTLS，绝不降级明文发信
    let tls_mode = if account.smtp_port == 465 {
        Tls::Wrapper(tls_params)
    } else {
        Tls::Required(tls_params)
    };

    let creds = Credentials::new(account.email.clone(), password.to_string());

    // 若启用了本地代理，则强制通过本地临时 TCP 转发器走代理隧道（空地址会在 connect_tcp 中直接报错，绝不静默直连）
    let use_proxy = proxy_cfg.map(|p| p.enabled).unwrap_or(false);

    let (connect_host, connect_port, _relay_guard) = if use_proxy {
        let upstream = proxy::connect_tcp(&account.smtp_host, account.smtp_port, proxy_cfg)
            .await
            .context("通过代理连接 SMTP 服务器失败")?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("创建本地 SMTP 代理转发端口失败")?;
        let local_port = listener.local_addr()?.port();
        let handle = tokio::spawn(async move {
            if let Ok((mut client_stream, _)) = listener.accept().await {
                let mut upstream = upstream;
                let _ = tokio::io::copy_bidirectional(&mut client_stream, &mut upstream).await;
            }
        });
        ("127.0.0.1".to_string(), local_port, Some(handle))
    } else {
        (account.smtp_host.clone(), account.smtp_port, None)
    };

    let mut mailer_builder =
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&connect_host)
            .port(connect_port)
            .tls(tls_mode)
            .credentials(creds)
            .timeout(Some(Duration::from_secs(20)));

    if account.auth_type == "oauth2" {
        mailer_builder = mailer_builder.authentication(vec![Mechanism::Xoauth2]);
    }

    let mailer = mailer_builder.build();

    mailer
        .send(message)
        .await
        .context("SMTP 发送邮件失败，请检查 SMTP 服务器、端口与授权码")?;

    Ok(())
}

fn normalize_message_id_token(raw: &str) -> Option<String> {
    let inner = raw.trim().trim_start_matches('<').trim_end_matches('>').trim();
    if inner.is_empty() || inner.contains(char::is_whitespace) {
        return None;
    }
    Some(format!("<{inner}>"))
}

fn plain_to_basic_html(plain: &str) -> String {
    let escaped = plain
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br />");
    format!(
        "<div style=\"font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif;font-size:14px;line-height:1.6;\">{escaped}</div>"
    )
}
