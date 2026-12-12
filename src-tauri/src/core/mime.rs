use crate::storage::db::{NewAttachment, NewMessageHeader};
use anyhow::{Context, Result};
use base64::Engine;
use mail_parser::{HeaderValue, Message, MessageParser, MimeHeaders};
use sha2::{Digest, Sha256};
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

        // 附件落盘保存：若文件不存在或磁盘长度与 MIME 载荷不一致，采用全局唯一临时文件 + 原子重命名修复残缺缓存
        // 序号和内容摘要只用于目录。转发保留文件名，换服务器后复用 UID 也不会覆盖旧草稿。
        let digest = format!("{:x}", Sha256::digest(bytes));
        let part_dir = attach_dir.join(format!("{}-{}", idx + 1, &digest[..32]));
        fs::create_dir_all(&part_dir).await?;
        let target_path = part_dir.join(&safe_name);
        let expected_len = bytes.len() as u64;
        let cache_valid = tokio::fs::metadata(&target_path)
            .await
            .map(|m| m.is_file() && m.len() == expected_len)
            .unwrap_or(false);
        if !cache_valid {
            let tmp_path = part_dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
            let mut file = File::create(&tmp_path).await?;
            file.write_all(bytes).await?;
            file.flush().await?;
            drop(file);
            if let Err(rename_err) = fs::rename(&tmp_path, &target_path).await {
                // 若并发任务已抢先写入完整目标文件，则安全复用并清理自己的临时文件；否则先删旧残缺文件再重试 rename
                let already_complete = tokio::fs::metadata(&target_path)
                    .await
                    .map(|m| m.is_file() && m.len() == expected_len)
                    .unwrap_or(false);
                if already_complete {
                    let _ = fs::remove_file(&tmp_path).await;
                } else {
                    let _ = fs::remove_file(&target_path).await;
                    if let Err(retry_err) = fs::rename(&tmp_path, &target_path).await {
                        let still_complete = tokio::fs::metadata(&target_path)
                            .await
                            .map(|m| m.is_file() && m.len() == expected_len)
                            .unwrap_or(false);
                        let _ = fs::remove_file(&tmp_path).await;
                        if !still_complete {
                            return Err(retry_err)
                                .with_context(|| format!("写入附件缓存失败（首次: {rename_err}）"));
                        }
                    }
                }
            }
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
                    Some(name) => {
                        let needs_quote = name.contains(',')
                            || name.contains(';')
                            || name.contains('"')
                            || name.contains('<')
                            || name.contains('>');
                        if needs_quote {
                            let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
                            Some(format!("\"{escaped}\" <{email}>"))
                        } else {
                            Some(format!("{name} <{email}>"))
                        }
                    }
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
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    // Windows 设备名即便带扩展名也不可用。
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        return format!("_{trimmed}");
    }
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forwarded_files_keep_display_name_and_distinct_content() {
        let root = std::env::temp_dir().join(format!("mail-name-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).await.unwrap();
        let eml = root.join("one.eml");
        let mut paths = Vec::new();
        for body in ["first", "other"] {
            let raw=format!("From: a@example.invalid\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=q\r\n\r\n--q\r\nContent-Type: text/plain\r\n\r\ntest\r\n--q\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"2_report.bin\"\r\n\r\n{body}\r\n--q--\r\n");
            fs::write(&eml, raw).await.unwrap();
            let part = parse_eml_file(&eml, &root)
                .await
                .unwrap()
                .attachments
                .remove(0);
            assert_eq!(
                Path::new(&part.saved_path).file_name().unwrap(),
                "2_report.bin"
            );
            paths.push(part.saved_path);
        }
        assert_ne!(paths[0], paths[1]);
        assert_eq!(fs::read(&paths[0]).await.unwrap(), b"first");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        fs::remove_dir_all(root).await.unwrap();
    }

    #[test]
    fn extract_address_list_quotes_display_name_with_comma() {
        let raw = b"From: \"Doe, Jane\" <jane@example.com>\r\nTo: \"Doe, Jane\" <jane@example.com>, Bob <bob@example.com>\r\nSubject: test\r\n\r\nhi";
        let msg = MessageParser::default().parse(raw).unwrap();
        let to = extract_address_list(msg.to());
        assert_eq!(
            to,
            vec![
                "\"Doe, Jane\" <jane@example.com>".to_string(),
                "Bob <bob@example.com>".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn parse_eml_repairs_truncated_cached_attachment() {
        let base = std::env::temp_dir().join(format!(
            "juyou_mime_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let attach_dir = base.join("attachments");
        fs::create_dir_all(&attach_dir).await.unwrap();
        let eml_path = base.join("sample.eml");
        let eml = concat!(
            "From: a@example.com\r\n",
            "To: b@example.com\r\n",
            "Subject: Att\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"bnd\"\r\n\r\n",
            "--bnd\r\n",
            "Content-Type: text/plain\r\n\r\n",
            "hello\r\n",
            "--bnd\r\n",
            "Content-Type: application/octet-stream; name=\"demo.bin\"\r\n",
            "Content-Disposition: attachment; filename=\"demo.bin\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "MTIzNDU2\r\n",
            "--bnd--\r\n"
        );
        fs::write(&eml_path, eml.as_bytes()).await.unwrap();

        // 首次解析提取 6 字节附件 ("123456")
        let first = parse_eml_file(&eml_path, &attach_dir).await.unwrap();
        assert_eq!(first.attachments.len(), 1);
        let saved = Path::new(&first.attachments[0].saved_path);
        assert_eq!(fs::read(saved).await.unwrap(), b"123456");

        // 人为截短缓存附件至 2 字节，再次打开必须自动修复为完整 6 字节
        fs::write(saved, b"12").await.unwrap();
        assert_eq!(fs::read(saved).await.unwrap().len(), 2);

        let second = parse_eml_file(&eml_path, &attach_dir).await.unwrap();
        assert_eq!(second.attachments[0].size, 6);
        assert_eq!(fs::read(saved).await.unwrap(), b"123456");

        let _ = fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn parse_eml_handles_concurrent_attachment_extraction_without_error() {
        let base = std::env::temp_dir().join(format!(
            "juyou_mime_conc_{}",
            uuid::Uuid::new_v4()
        ));
        let attach_dir = base.join("attachments");
        fs::create_dir_all(&attach_dir).await.unwrap();
        let eml_path = base.join("conc.eml");
        let eml = concat!(
            "From: a@example.com\r\n",
            "To: b@example.com\r\n",
            "Subject: Concurrent\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"bnd\"\r\n\r\n",
            "--bnd\r\n",
            "Content-Type: text/plain\r\n\r\n",
            "hello\r\n",
            "--bnd\r\n",
            "Content-Type: application/octet-stream; name=\"conc.bin\"\r\n",
            "Content-Disposition: attachment; filename=\"conc.bin\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "MTIzNDU2Nzg5MA==\r\n",
            "--bnd--\r\n"
        );
        fs::write(&eml_path, eml.as_bytes()).await.unwrap();

        let mut handles = Vec::new();
        for _ in 0..12 {
            let e = eml_path.clone();
            let a = attach_dir.clone();
            handles.push(tokio::spawn(async move { parse_eml_file(&e, &a).await }));
        }
        for h in handles {
            let res = h.await.unwrap().expect("并发解析附件不应报错");
            assert_eq!(res.attachments.len(), 1);
            assert_eq!(res.attachments[0].size, 10);
        }

        let _ = fs::remove_dir_all(&base).await;
    }
}
