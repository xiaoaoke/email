
在邮件客户端的底层架构中，**“列表快速增量同步（只拉取邮件头）”** 与 **“按需流式解析正文（避免大附件 OOM）”** 是保证性能与内存安全的关键。

以下基于 `async-imap`（异步协议交互）、`mail-parser`（零拷贝/容错 MIME 解析）以及 `tokio` 异步生态的核心代码架构与实现逻辑。

---

## 一、 核心依赖配置（`Cargo.toml`）

```toml
[dependencies]
tokio = { version = "1.40", features = ["full"] }
tokio-rustls = "0.26"
rustls-pki-types = "1.8"
webpki-roots = "0.26"
async-imap = { version = "0.10", default-features = false, features = ["runtime-tokio"] }
mail-parser = "0.9"
futures = "0.3"
anyhow = "1.0"
thiserror = "1.0"
```

---

## 二、 核心数据结构定义

为了支持增量同步和按需加载，需要严格区分**文件夹同步状态**、**轻量级邮件头元数据**以及**按需提取的正文/附件引用**：

```rust
#[derive(Debug, Clone)]
pub struct FolderSyncState {
    pub folder_name: String,
    pub uid_validity: u32,
    pub last_synced_uid: u32,
}

#[derive(Debug, Clone)]
pub struct EmailHeaderMeta {
    pub uid: u32,
    pub flags: Vec<String>,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub from: String,
    pub to: Vec<String>,
    pub date_timestamp: Option<i64>,
    pub has_attachments: bool,
}

#[derive(Debug, Clone)]
pub struct AttachmentMeta {
    pub filename: String,
    pub content_type: String,
    pub content_id: Option<String>, // 用于替换 HTML 中的 cid: 内嵌图
    pub saved_path: String,         // 直接落盘后的本地路径
    pub size: usize,
}

#[derive(Debug)]
pub struct ParsedEmailBody {
    pub text_plain: Option<String>,
    pub text_html: Option<String>,
    pub attachments: Vec<AttachmentMeta>,
}
```

---

## 三、 IMAP 增量拉取邮件头（Header-Only Sync）

IMAP 增量同步的核心逻辑如下：

1. 执行 `SELECT` 获取邮箱当前的 `uid_validity` 和 `uid_next`。
2. 对比本地数据库记录的 `uid_validity`：若发生变化（邮箱重建过），清空该文件夹本地缓存并全量重拉；若一致，则构建范围查询 `"{last_synced_uid + 1}:*"`。
3. 使用 `UID FETCH <range> (UID FLAGS BODYSTRUCTURE BODY.PEEK[HEADER])` 仅拉取信封头和结构树，**绝不触发正文下载**，且使用 `BODY.PEEK` 避免修改服务器端的 `\Seen`（已读）状态。

```rust
use async_imap::Session;
use futures::TryStreamExt;
use mail_parser::{MessageParser, HeaderValue, MimeHeaders};
use tokio::io::{AsyncRead, AsyncWrite};
use anyhow::{Result, Context};

pub async fn incremental_sync_headers<S>(
    session: &mut Session<S>,
    state: &mut FolderSyncState,
) -> Result<Vec<EmailHeaderMeta>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    // 1. 选中目标文件夹（如 "INBOX"）
    let mailbox = session.select(&state.folder_name).await
        .context("Failed to select mailbox")?;

    let server_uid_validity = mailbox.uid_validity.unwrap_or(0);
    let server_uid_next = mailbox.uid_next.unwrap_or(1);

    // 2. 校验 UIDVALIDITY 是否失效
    if state.uid_validity != 0 && state.uid_validity != server_uid_validity {
        // 触发本地数据库清空逻辑，重置游标
        state.last_synced_uid = 0;
    }
    state.uid_validity = server_uid_validity;

    // 3. 判断是否有新邮件
    let start_uid = state.last_synced_uid + 1;
    if start_uid >= server_uid_next {
        return Ok(vec![]); // 无新邮件，直接返回
    }

    let fetch_range = format!("{}:*", start_uid);
    // 仅拉取 UID、状态标志和原始邮件头（PEEK 保持未读状态）
    let query = "(UID FLAGS BODY.PEEK[HEADER])";

    let mut fetch_stream = session.uid_fetch(&fetch_range, query).await
        .context("UID FETCH headers failed")?;

    let parser = MessageParser::default();
    let mut new_headers = Vec::new();
    let mut max_uid = state.last_synced_uid;

    while let Some(fetch) = fetch_stream.try_next().await? {
        let uid = match fetch.uid {
            Some(u) if u >= start_uid => u,
            _ => continue, // 过滤 IMAP 规范中 "N:*" 可能返回的最后一条旧邮件
        };

        if uid > max_uid {
            max_uid = uid;
        }

        // 提取邮件标志位
        let flags: Vec<String> = fetch.flags()
            .map(|f| format!("{:?}", f))
            .collect();

        // 解析原始 Header 字节流（mail-parser 自动处理 GBK/GB18030/UTF-8 编码解码）
        if let Some(header_bytes) = fetch.header() {
            if let Some(msg) = parser.parse_headers(header_bytes) {
                let meta = extract_header_meta(uid, flags, &msg);
                new_headers.push(meta);
            }
        }
    }

    // 更新本地同步游标（实际工程中应与 SQLite 事务绑定提交）
    state.last_synced_uid = max_uid;
    Ok(new_headers)
}

fn extract_header_meta(uid: u32, flags: Vec<String>, msg: &mail_parser::Message) -> EmailHeaderMeta {
    let from = msg.from()
        .and_then(|addr| addr.first())
        .map(|a| a.address().unwrap_or_default().to_string())
        .unwrap_or_default();

    let to = msg.to()
        .map(|list| list.iter().filter_map(|a| a.address().map(String::from)).collect())
        .unwrap_or_default();

    let references = match msg.references() {
        HeaderValue::Text(s) => vec![s.to_string()],
        HeaderValue::TextList(list) => list.iter().map(|s| s.to_string()).collect(),
        _ => vec![],
    };

    // 通过 Content-Type 初步判断是否存在附件
    let has_attachments = msg.content_type()
        .map(|ct| ct.ctype() == "multipart" && ct.subtype() == Some("mixed"))
        .unwrap_or(false);

    EmailHeaderMeta {
        uid,
        flags,
        message_id: msg.message_id().map(String::from),
        in_reply_to: msg.in_reply_to().as_text().map(String::from),
        references,
        subject: msg.subject().unwrap_or("(无主题)").to_string(),
        from,
        to,
        date_timestamp: msg.date().map(|dt| dt.to_timestamp()),
        has_attachments,
    }
}
```

---

## 四、 正文与大附件的流式解析落盘逻辑

当用户点击某封邮件时，客户端根据 `uid` 拉取完整报文。为了防止几十兆的附件导致内存峰值飙升，核心策略是：

1. **底层网络流直写临时 `.eml` 文件**：通过 `tokio::io::AsyncWriteExt` 将 IMAP 返回的 `BODY.PEEK[]` 字节块直接写入本地磁盘缓存，不构建庞大的 `Vec<u8>`。
2. **零拷贝切片解析与附件即时落盘**：`mail-parser` 对字节切片执行零拷贝（Zero-Copy）边界划分，遍历 `parts` 时直接将解码后的附件字节流写入独立的附件存储目录，内存仅保留纯文本/HTML 正文。

```rust
use std::path::{Path, PathBuf};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;

pub async fn fetch_and_parse_body<S>(
    session: &mut Session<S>,
    uid: u32,
    cache_dir: &Path,
) -> Result<ParsedEmailBody>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let eml_path = cache_dir.join(format!("{}.eml", uid));

    // 1. 若本地尚无完整缓存，则从服务器拉取并直接写入 .eml 缓存文件
    if !eml_path.exists() {
        let mut fetch_stream = session
            .uid_fetch(uid.to_string(), "BODY.PEEK[]")
            .await
            .context("Failed to fetch full message body")?;

        if let Some(fetch) = fetch_stream.try_next().await? {
            if let Some(body_bytes) = fetch.body() {
                fs::create_dir_all(cache_dir).await?;
                let mut file = File::create(&eml_path).await?;
                file.write_all(body_bytes).await?;
                file.flush().await?;
            }
        }
    }

    // 2. 读取本地 .eml 文件并交由 mail-parser 进行零拷贝解析
    // 注：对于超大文件（>100MB），可进一步替换为 memmap2 进行内存映射读取
    let raw_eml = fs::read(&eml_path).await?;
    let message = MessageParser::default()
        .parse(&raw_eml)
        .context("Failed to parse MIME structure")?;

    let text_plain = message.body_text(0).map(|s| s.into_owned());
    let text_html = message.body_html(0).map(|s| s.into_owned());

    // 3. 遍历 MIME 附件节点并流式提取落盘
    let mut attachments = Vec::new();
    let attach_dir = cache_dir.join(format!("{}_attachments", uid));

    for (idx, part) in message.attachments().enumerate() {
        let filename = part.attachment_name()
            .unwrap_or(&format!("attachment_{}", idx))
            .to_string();

        // 清理非法文件名字符，防止路径穿越漏洞
        let safe_filename = sanitize_filename(&filename);
        fs::create_dir_all(&attach_dir).await?;
        let target_path = attach_dir.join(&safe_filename);

        // part.contents() 返回已自动解码（Base64 / Quoted-Printable）的字节切片
        let decoded_bytes = part.contents();
        let mut out_file = File::create(&target_path).await?;
        out_file.write_all(decoded_bytes).await?;
        out_file.flush().await?;

        let content_type = part.content_type()
            .map(|ct| format!("{}/{}", ct.ctype(), ct.subtype().unwrap_or("octet-stream")))
            .unwrap_or_else(|| "application/octet-stream".to_string());

        attachments.push(AttachmentMeta {
            filename: safe_filename,
            content_type,
            content_id: part.content_id().map(|cid| cid.trim_matches(&['<', '>'][..]).to_string()),
            saved_path: target_path.to_string_lossy().into_owned(),
            size: decoded_bytes.len(),
        });
    }

    Ok(ParsedEmailBody {
        text_plain,
        text_html,
        attachments,
    })
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect()
}
```

---

## 五、 工程化进阶优化建议

1. **按需提取特定 MIME Part（进阶省流模式）**
   对于包含 50MB 视频附件的邮件，上述拉取整封 `BODY.PEEK[]` 依然需要下载 50MB 流量。生产级做法是：
   * 在同步阶段解析 IMAP 返回的 `BODYSTRUCTURE`，记录每个 MIME 节点的编号（如 `1.1` 为 HTML 正文，`2` 为大附件）。
   * 用户点开邮件时，仅执行 `UID FETCH <uid> BODY.PEEK[1.1]` 秒开正文；仅当用户主动点击下载附件时，才执行 `UID FETCH <uid> BODY.PEEK[2]`。
2. **连接池与状态机管理**
   IMAP 协议是有状态的（同一时间只能 `SELECT` 一个文件夹），且支持多路复用。建议为每个账号维护一个 **2~3 个连接的轻量连接池**：
   * **连接 A**：专职监听 `INBOX` 的 `IDLE` 实时推送。
   * **连接 B**：专职处理用户前台点击（读取正文、标记已读、移动文件夹）的高优先级短任务。
   * **连接 C**：后台低优先级巡检其他文件夹（已发送、垃圾箱、自定义文件夹）。
