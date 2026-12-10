use crate::storage::db::{NewAttachment, NewMessageHeader};
use anyhow::{Context, Result};
use base64::Engine;
use mail_parser::{HeaderValue, Message, MessageParser, MimeHeaders};
use std::collections::HashMap;
use std::path::Path;
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;

#[derive(Debug)]
pub struct ParsedBodyResult {
    pub text_plain: Option<String>,
    pub text_html: Option<String>,
    pub snippet: String,
    pub attachments: Vec<NewAttachment>,
}

pub fn extract_header_meta(
    uid: u32,
    is_seen: bool,
    is_flagged: bool,
    raw_header: &[u8],
) -> Option<NewMessageHeader> {
    let parser = MessageParser::default();
    let msg = parser.parse_headers(raw_header)?;

    let (from_name, from_addr) = extract_first_address(&msg);
    let reply_to = msg
        .reply_to()
        .and_then(|a| a.first())
        .and_then(|a| a.address())
        .map(String::from);
    let to_list = extract_address_list(msg.to());
    let cc_list = extract_address_list(msg.cc());
    let references = match msg.references() {
        HeaderValue::Text(s) => vec![s.to_string()],
        HeaderValue::TextList(list) => list.iter().map(|s| s.to_string()).collect(),
        _ => vec![],
    };

    let has_attachments = msg
        .content_type()
        .map(|ct| ct.ctype().eq_ignore_ascii_case("multipart") && ct.subtype() == Some("mixed"))
        .unwrap_or(false);

    let subject = msg
        .subject()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("(无主题)")
        .to_string();

    Some(NewMessageHeader {
        uid,
        message_id: msg.message_id().map(String::from),
        in_reply_to: msg.in_reply_to().as_text().map(String::from),
        references_json: serde_json::to_string(&references).unwrap_or_else(|_| "[]".into()),
        subject,
        from_name,
        from_addr,
        reply_to,
        to_json: serde_json::to_string(&to_list).unwrap_or_else(|_| "[]".into()),
        cc_json: serde_json::to_string(&cc_list).unwrap_or_else(|_| "[]".into()),
        date_ts: msg.date().map(|d| d.to_timestamp()).unwrap_or(0),
        is_seen,
        is_flagged,
        has_attachments,
    })
}

pub async fn parse_eml_file(eml_path: &Path, attach_dir: &Path) -> Result<ParsedBodyResult> {
    let raw = fs::read(eml_path)
        .await
        .with_context(|| format!("读取本地 .eml 缓存失败: {}", eml_path.display()))?;

    let message = MessageParser::default()
        .parse(&raw)
        .context("解析 MIME 邮件结构失败")?;

    // 仅提取真正的 text/plain 部分；若邮件仅有 text/html，用我们严格剔除 <style>/<script> 的转换器生成干净纯文本
    let mut text_html = message.body_html(0).map(|s| s.into_owned());
    let has_native_plain = message.text_bodies().any(|part| {
        part.content_type()
            .map(|ct| {
                ct.ctype().eq_ignore_ascii_case("text")
                    && ct.subtype().map(|s| s.eq_ignore_ascii_case("plain")).unwrap_or(false)
            })
            .unwrap_or(false)
    });
    let text_plain = if has_native_plain {
        message.body_text(0).map(|s| s.into_owned())
    } else {
        text_html.as_deref().map(html_to_clean_text)
    };

    let mut cid_data_urls: HashMap<String, String> = HashMap::new();
    let mut attachments = Vec::new();

    for (idx, part) in message.attachments().enumerate() {
        let raw_name = part
            .attachment_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("attachment_{}", idx + 1));
        let safe_name = sanitize_filename(&raw_name);
        let content_type = part
            .content_type()
            .map(|ct| {
                format!(
                    "{}/{}",
                    ct.ctype(),
                    ct.subtype().unwrap_or("octet-stream")
                )
            })
            .unwrap_or_else(|| "application/octet-stream".to_string());

        let content_id = part
            .content_id()
            .map(|cid| cid.trim().trim_matches(|c| c == '<' || c == '>').to_string());

        let bytes = part.contents();

        // 若是内嵌图片且带有 Content-ID，生成 Data URI 供沙箱 iframe 直接安全渲染
        if let Some(ref cid) = content_id {
            if content_type.starts_with("image/") && bytes.len() <= 8 * 1024 * 1024 {
                let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                cid_data_urls.insert(cid.clone(), format!("data:{content_type};base64,{encoded}"));
            }
        }

        // 附件落盘保存
        fs::create_dir_all(attach_dir).await?;
        let target_path = attach_dir.join(format!("{}_{}", idx + 1, safe_name));
        if !target_path.exists() {
            let mut file = File::create(&target_path).await?;
            file.write_all(bytes).await?;
            file.flush().await?;
        }

        // 仅把非纯内嵌图片（或带明确文件名的）列入附件列表
        let is_inline_only = content_id.is_some()
            && part.attachment_name().is_none()
            && content_type.starts_with("image/");

        if !is_inline_only {
            attachments.push(NewAttachment {
                filename: safe_name,
                content_type,
                content_id,
                size: bytes.len() as i64,
                saved_path: target_path.to_string_lossy().into_owned(),
            });
        }
    }

    if let Some(ref mut html) = text_html {
        for (cid, data_url) in &cid_data_urls {
            *html = html
                .replace(&format!("cid:{cid}"), data_url)
                .replace(&format!("CID:{cid}"), data_url);
        }
    }

    let snippet = build_snippet(text_plain.as_deref(), text_html.as_deref());

    Ok(ParsedBodyResult {
        text_plain,
        text_html,
        snippet,
        attachments,
    })
}

fn extract_first_address(msg: &Message<'_>) -> (String, String) {
    if let Some(addr) = msg.from().and_then(|a| a.first()) {
        let email = addr.address().unwrap_or_default().to_string();
        let name = addr
            .name()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| email.clone());
        (name, email)
    } else {
        ("未知发件人".to_string(), String::new())
    }
}

fn extract_address_list(addr: Option<&mail_parser::Address<'_>>) -> Vec<String> {
    addr.map(|list| {
        list.iter()
            .filter_map(|a| {
                let email = a.address()?;
                match a.name().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                    Some(name) => Some(format!("{name} <{email}>")),
                    None => Some(email.to_string()),
                }
            })
            .collect()
    })
    .unwrap_or_default()
}

fn build_snippet(text_plain: Option<&str>, text_html: Option<&str>) -> String {
    let source = if let Some(plain) = text_plain {
        plain.to_string()
    } else if let Some(html) = text_html {
        html_to_clean_text(html)
    } else {
        String::new()
    };

    source
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

fn html_to_clean_text(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len.min(1024));
    let mut i = 0;

    while i < len {
        if bytes[i] == b'<' {
            // 跳过 HTML 注释 <!-- ... -->
            if lower_bytes[i..].starts_with(b"<!--") {
                if let Some(end) = lower[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            // 跳过 <style>/<script>/<head>/<title>/<noscript> 整块内容，防止 CSS/JS 泄漏
            let mut skipped_block = false;
            for tag in ["style", "script", "head", "title", "noscript"] {
                let open_prefix = format!("<{tag}");
                if lower[i..].starts_with(&open_prefix) {
                    let after = i + open_prefix.len();
                    let boundary_ok = after >= len
                        || matches!(bytes[after], b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/');
                    if boundary_ok {
                        let close_tag = format!("</{tag}>");
                        if let Some(end) = lower[after..].find(&close_tag) {
                            i = after + end + close_tag.len();
                        } else {
                            i = len;
                        }
                        skipped_block = true;
                        break;
                    }
                }
            }
            if skipped_block {
                continue;
            }
            // 块级结束标签或 <br> 保留换行，提升回复引用可读性
            if let Some(end) = input[i..].find('>') {
                let tag_slice = lower[i + 1..i + end].trim();
                let is_break = tag_slice.starts_with("br")
                    || tag_slice.starts_with("/p")
                    || tag_slice.starts_with("/div")
                    || tag_slice.starts_with("/tr")
                    || tag_slice.starts_with("/li")
                    || tag_slice.starts_with("/h");
                out.push(if is_break { '\n' } else { ' ' });
                i += end + 1;
                continue;
            } else {
                break;
            }
        }

        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");

    // 整理每行空白并压缩连续空行
    let mut lines = Vec::new();
    let mut prev_empty = true;
    for raw_line in decoded.lines() {
        let cleaned = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.is_empty() {
            if !prev_empty {
                lines.push(String::new());
                prev_empty = true;
            }
        } else {
            lines.push(cleaned);
            prev_empty = false;
        }
    }
    lines.join("\n").trim().to_string()
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.to_string()
    }
}
