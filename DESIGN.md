# 邮箱管理工具 — 最终开发方案（DESIGN.md）

> 目标：打造一款轻量、高性能、注重隐私的 PC 桌面端多账号邮箱管理工具（纯本地直连模式）。  
> 工作目录：`D:\daimacang\email`

---

## 1. 已确认的产品与技术边界

| 维度 | 最终决策 | 说明 |
| :--- | :--- | :--- |
| **运行形态** | PC 桌面端（Windows 优先，兼容 macOS） | 仅 PC 端，不做移动端 FFI 桥接，架构保持精简 |
| **架构模式** | 纯本地直连（IMAP / SMTP） | 零云端服务器成本、无隐私与凭据托管风险 |
| **技术栈** | **Tauri 2.0 + Rust + React + TypeScript + SQLite** | 体积小、内存低、高并发同步不卡顿 |
| **首期邮箱适配** | 国内主流邮箱（QQ、163/126、阿里企业邮、腾讯企业邮） | 授权码登录 + 域名自动配置；底层同时兼容自定义 IMAP/SMTP |
| **MVP 范围** | 标准收发闭环 | 多账号管理、聚合收件箱、增量同步、安全阅读、写信/回复/转发、附件管理 |

---

## 2. 系统总体架构

采用 **Tauri 2.0 双层架构**，前端负责视图与交互，Rust 后端负责协议通信、流式解析、本地存储与凭据安全，两者通过 Tauri Commands（请求/响应）与 Events（后台同步进度、新邮件推送）通信。

```text
+-------------------------------------------------------------------+
|  Frontend (React + TypeScript + Vite + Tailwind CSS)              |
|  - 左侧栏：账号切换 / 聚合收件箱 / 文件夹树                        |
|  - 中间栏：虚拟滚动邮件列表（支持未读/附件标识、快捷操作）          |
|  - 右侧栏：安全阅读区（Sandboxed iframe） / 写信编辑器              |
+---------------------------+---------------------------------------+
                            | Tauri IPC (Commands + Events)
+---------------------------v---------------------------------------+
|  Backend (Rust + Tokio Async Runtime)                             |
|  +------------------+  +------------------+  +-----------------+  |
|  | Account & Config |  | IMAP Sync Engine |  | SMTP Sender     |  |
|  | 自动发现/凭据库   |  | 增量头/按需正文   |  | 发信/回复/附件   |  |
|  +------------------+  +------------------+  +-----------------+  |
|  +------------------+  +------------------+  +-----------------+  |
|  | MIME Parser      |  | SQLite (WAL)     |  | File Cache      |  |
|  | 零拷贝/乱码容错   |  | 元数据 + FTS5    |  | .eml + 附件落盘  |  |
|  +------------------+  +------------------+  +-----------------+  |
+-------------------------------------------------------------------+
```

---

## 3. 核心技术栈与依赖选型

### 3.1 后端（Rust / Tauri 2.0）
- **桌面框架**：`tauri` 2.x（含 `tauri-plugin-dialog` 文件选择、`tauri-plugin-opener` 打开本地附件）
- **异步运行时**：`tokio`（多线程异步运行时）
- **TLS**：`tokio-rustls` + `webpki-roots`（避免 Windows 下 OpenSSL 编译麻烦）
- **IMAP 收信**：`async-imap`（`runtime-tokio`）
- **SMTP 发信**：`lettre`（支持异步 Tokio + Rustls + MIME 多附件构建）
- **MIME 解析**：`mail-parser`（自动处理 Base64/QP 解码、GBK/GB18030/UTF-8 编码容错）
- **本地数据库**：`rusqlite`（启用 `bundled` + `fts5`，零系统库依赖，开启 WAL 模式）
- **系统凭据库**：`keyring`（Windows 写入 Credential Manager，密码/授权码绝不明文落库）
- **序列化/错误处理**：`serde`、`serde_json`、`thiserror`、`anyhow`

### 3.2 前端（React + TypeScript）
- **构建与语言**：Vite + React 18/19 + TypeScript
- **样式**：Tailwind CSS（轻量、易维护）
- **列表性能**：`@tanstack/react-virtual`（支撑万级邮件列表流畅滚动）
- **状态与数据**：Zustand（UI/选中状态）+ TanStack Query 或直接封装 Tauri Invoke Hook
- **富文本写信**：TipTap（轻量、可控、易于导出干净 HTML）
- **HTML 清洗**：前端配合 `DOMPurify` + 沙箱 `iframe` 双重防护

---

## 4. 目录结构规划（`D:\daimacang\email`）

```text
D:\daimacang\email\
├── DESIGN.md                 # 本设计文档
├── package.json              # 前端依赖与脚本
├── src/                      # React 前端源码
│   ├── api/                  # Tauri invoke 封装与事件监听
│   ├── components/           # 布局、邮件列表、阅读器 iframe、写信器、账号弹窗
│   ├── stores/               # 前端状态管理
│   └── types/                # 与 Rust 对齐的 TypeScript 类型
└── src-tauri/                # Tauri + Rust 后端源码
    ├── Cargo.toml
    ├── tauri.conf.json
    └── src/
        ├── main.rs / lib.rs  # Tauri 入口与 Command 注册
        ├── commands/         # 对外暴露的 IPC 命令（account/mail/folder/compose）
        ├── core/
        │   ├── providers.rs  # 国内主流邮箱自动发现配置表
        │   ├── keyring.rs    # 系统凭据安全读写
        │   ├── imap.rs       # IMAP 连接、增量同步、按需正文/附件拉取、IDLE
        │   ├── smtp.rs       # SMTP 发信（含回复/转发/附件）
        │   └── mime.rs       # MIME 解析、cid 替换、文件名安全清洗
        └── storage/
            ├── db.rs         # SQLite 连接池、WAL 初始化与 Schema 迁移
            └── cache.rs      # 本地 .eml 与附件目录管理
```

---

## 5. 核心模块设计

### 5.1 国内邮箱自动发现与鉴权
内置常见域名映射表，用户输入邮箱地址即可自动填充服务器与端口，并展示对应邮箱获取授权码的简明引导：

| 邮箱后缀 | IMAP 服务器 | IMAP 端口 | SMTP 服务器 | SMTP 端口 | 加密方式 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `@qq.com` / `@foxmail.com` | `imap.qq.com` | `993` | `smtp.qq.com` | `465` | SSL/TLS |
| `@163.com` | `imap.163.com` | `993` | `smtp.163.com` | `465` | SSL/TLS |
| `@126.com` | `imap.126.com` | `993` | `smtp.126.com` | `465` | SSL/TLS |
| `@yeah.net` | `imap.yeah.net` | `993` | `smtp.yeah.net` | `465` | SSL/TLS |
| 腾讯企业邮 | `imap.exmail.qq.com` | `993` | `smtp.exmail.qq.com` | `465` | SSL/TLS |
| 阿里企业邮 | `imap.qiye.aliyun.com` | `993` | `smtp.qiye.aliyun.com` | `465` | SSL/TLS |
| 其他自定义 | 用户手动填写 | 默认 `993` | 用户手动填写 | 默认 `465`/`587` | SSL / STARTTLS |

> **特别注意（163/126 邮箱）**：网易 IMAP 服务器要求连接后发送 `ID` 命令（如 `("name" "EmailClient" "version" "0.1.0")`），否则可能返回 `Unsafe Login` 拒绝拉取。MVP 阶段必须在 IMAP 登录后自动发送标准 IMAP `ID` 扩展命令。

### 5.2 SQLite 数据库核心表设计（WAL 模式）
- `accounts`：`id`, `email`, `display_name`, `imap_host`, `imap_port`, `smtp_host`, `smtp_port`, `use_ssl`, `created_at`（**不存密码/授权码**，仅以 `account_id` 为 key 从系统 `keyring` 读取）
- `folders`：`id`, `account_id`, `name`, `remote_name`, `role`（`inbox`/`sent`/`drafts`/`trash`/`junk`/`custom`）, `uid_validity`, `last_synced_uid`, `unread_count`
- `messages`：`id`, `account_id`, `folder_id`, `uid`, `message_id`, `in_reply_to`, `references_json`, `subject`, `from_name`, `from_addr`, `to_json`, `cc_json`, `date_ts`, `snippet`, `is_seen`, `is_flagged`, `has_attachments`, `body_fetched`, `eml_path`
  - 联合唯一索引：`UNIQUE(account_id, folder_id, uid)`
  - 聚合收件箱索引：`INDEX(date_ts DESC)`、`INDEX(folder_id, date_ts DESC)`
- `attachments`：`id`, `message_id`, `part_id`, `filename`, `content_type`, `content_id`, `size`, `saved_path`, `is_downloaded`

### 5.3 IMAP 增量同步与按需加载策略
1. **文件夹列表同步**：拉取 `LIST` 并映射中英文标准文件夹（如 `INBOX`、已发送、草稿箱、已删除、垃圾邮件）。
2. **邮件头增量同步**：
   - 校验 `UIDVALIDITY`：若变化则清空该文件夹本地记录并重置 `last_synced_uid = 0`。
   - 首次同步默认拉取最近 N 封（例如最新 200 封）实现秒开，并支持向下滚动加载更早历史邮件。
   - 增量范围查询 `UID FETCH <last+1>:* (UID FLAGS BODYSTRUCTURE BODY.PEEK[HEADER])`，使用 `PEEK` 保持服务器未读状态不被误改。
   - 同步游标与邮件头写入放在同一个 SQLite 事务中提交，防止中断导致数据不一致。
3. **正文与附件按需拉取（防 OOM）**：
   - 解析 `BODYSTRUCTURE` 记录正文节点与附件节点 `part_id`。
   - 点开邮件时优先拉取正文 Part（或在无大附件时拉取整封 `.eml` 缓存落盘），标记 `body_fetched = 1`。
   - 附件默认只展示文件名与大小，用户点击下载/打开时再按需落盘（或从已缓存 `.eml` 解码提取），并对文件名做路径穿越清洗。
4. **状态双向同步**：
   - 标记已读/未读、星标、删除、移动文件夹：先乐观更新本地 SQLite 保证 UI 瞬间响应，再异步执行 IMAP `UID STORE` / `UID MOVE` 同步到服务端。
5. **连接管理**：
   - MVP 阶段每账号维护 **1 个操作连接 + 1 个可选 IDLE/定时轮询连接**，避免过度复杂的连接池状态机，稳定后扩展。

### 5.4 HTML 安全渲染方案
- 邮件正文通过 `DOMPurify` 过滤危险标签（`<script>`、`<object>`、`<embed>`、`on*` 事件属性）后注入独立 `iframe`。
- `iframe` 设置 `sandbox="allow-same-origin allow-popups"`（严禁 `allow-scripts`），点击外链通过 Tauri `opener` 调用系统默认浏览器打开。
- 默认拦截远程图片（防止追踪像素泄露 IP/阅读时间），在邮件顶部提供“显示远程图片”按钮。
- 内嵌图片（`cid:xxx`）在 Rust 解析时落盘缓存，替换为受控的本地资源 URL（Tauri Asset Protocol 或 Data URI）。

---

## 6. 分阶段开发路线图与验收标准

### 阶段 0：环境与项目脚手架（1 天）
- 安装 Rust 工具链（`rustup`）并确认 MSVC Build Tools / WebView2 就绪。
- 在 `D:\daimacang\email` 初始化 Tauri 2.0 + React + TypeScript + Tailwind 骨架。
- **验收标准**：`npm run tauri dev` 成功启动桌面空白窗口，前后端基础 IPC 调用打通。

### 阶段 1：MVP 核心闭环 — 账号与收信阅读（第 1~2 周）
- 完成 SQLite Schema、WAL 初始化与系统 `keyring` 凭据存取。
- 实现国内邮箱自动发现配置、账号新增/测试连接/删除（含 163 IMAP `ID` 兼容）。
- 实现文件夹拉取 + IMAP 增量同步邮件头 + 虚拟滚动邮件列表 + “所有收件箱”聚合视图。
- 实现按需拉取正文、MIME 解析、HTML 沙箱安全渲染、`cid:` 内嵌图与远程图拦截开关。
- **验收标准**：真实接入至少 2 个不同国内邮箱（如 QQ + 163），可秒级增量收信、切换单账号/聚合收件箱、安全无乱码渲染含中文与图片的邮件。

### 阶段 2：MVP 完整闭环 — 发信、附件与状态同步（第 3~4 周）
- 实现 SMTP 写信、回复、全部回复、转发（TipTap 富文本 + 多附件上传）。
- 实现附件列表展示、按需下载、保存与系统默认程序打开。
- 实现已读/未读、星标、删除、移动文件夹的双向 IMAP 同步。
- 实现基础定时轮询 / IMAP IDLE 新邮件提醒与桌面通知。
- **验收标准**：完整跑通“收信 → 阅读/下载附件 → 回复/转发带附件 → 标记已读/删除”全链路，服务端网页版邮箱状态与客户端一致。

### 阶段 3：效率增强（MVP 之后的迭代）
- SQLite FTS5（`trigram` 分词器）本地全文搜索（中英文秒搜）。
- 会话聚合视图（Threading，基于 `Message-ID` / `In-Reply-To` / `References`）。
- 往来附件聚合、本地自动分类规则、Gmail/Outlook OAuth2 扩展。

---

## 7. 环境前置检查清单

在开始阶段 0 前，Windows 本机需确认具备以下依赖：
1. **Node.js**（已安装：`D:\nodejs\node.exe`）
2. **Microsoft Edge WebView2 Runtime**（Windows 10/11 通常内置）
3. **Visual Studio C++ Build Tools**（含 MSVC v143 与 Windows SDK，Rust 编译必需）
4. **Rust 工具链**（通过 `rustup` 安装 `stable-x86_64-pc-windows-msvc`）
