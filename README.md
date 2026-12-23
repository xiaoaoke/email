<p align="center">
  <img src="public/mail-logo.svg" alt="聚邮 Logo" width="84" />
</p>

<h1 align="center">聚邮</h1>

<p align="center">
  轻量、高性能、注重隐私的 PC 桌面端多账号邮箱管理工具（纯本地直连模式）
</p>

基于 **Tauri 2.0 + Rust + React + TypeScript + SQLite** 构建，原生编译期 LTO 瘦身，中文安装向导仅 **~3.05 MB**（免安装绿色单文件仅 **~7.57 MB**），零云端服务器中转，所有邮箱凭据与 OAuth 密钥均加密存储于操作系统凭据库，适合日常高频多账号办公与个人隐私收发。

> 最新版本：**[v0.4.1 Releases 下载](https://github.com/xiaoaoke/email/releases/tag/v0.4.1)**（提供 Windows 64 位中文安装向导 `.exe`、`.msi` 与免安装绿色便携版）

---

## 核心特性

- **现代化定制界面与三栏自由布局**
  - 采用 **自定义无边框纯白标题栏**，与主界面视觉一体融合，支持拖拽窗口、双击最大化/还原、最小化与一键隐藏到系统托盘。
  - 三栏布局分隔竖线支持 **左右拖动自由调节宽度**（带最小/最大宽度边界保护、双击复位与本地记忆）。
- **多账号一站式聚合与便捷管理**
  - 支持无限接入多个邮箱账号，「所有收件箱」按时间统一聚合展示。
  - 左侧账号列表支持 **折叠/展开**、**双击自定义显示名称**、**按住拖拽自由排序**（本地持久化）。
  - 支持随时 **编辑账号服务器配置 / 更换授权码**，OAuth2 账号支持 **原地重新授权更新令牌**（保留本地邮件与缓存）；设置页支持 **账号密码与配置加密导出 / 一键导入恢复**（PBKDF2-SHA256 + AES-256-GCM 加密或明文 JSON）。
- **国内外主流邮箱自动发现**
  - **国内邮箱**：QQ / Foxmail、网易 163 / 126 / Yeah（内置 RFC 2971 IMAP `ID` 命令兼容）、腾讯企业邮、阿里企业邮。
  - **海外邮箱**：Google Gmail（支持应用专用密码与 OAuth2）、Microsoft Outlook / Hotmail / Live（OAuth2 PKCE + `XOAUTH2`）、Apple iCloud、Yahoo Mail。
  - **通用邮箱**：支持任意自定义 IMAP / SMTP 服务器与端口。
- **防限流即时推送、直达弹窗、系统托盘与开机自启**
  - Rust 后台原生 IMAP `IDLE` 长连接 + 多账号错峰建连与温和退避防限流，支持在设置中自定义后台检查频率（`15s / 20s / 30s / 60s`），新邮件到达极速同步，并自动对账清理另一端已删除/移走的邮件。
  - 发信后自动同步并补拉「已发送」文件夹（适配网易 126/163 异步归档延迟），切换到任意文件夹自动静默增量同步。
  - 支持 **Windows 开机自动启动**，点击右上角关闭按钮自动隐藏至 **系统托盘** 后台驻留，单击托盘图标一键恢复窗口。
  - 来信时触发 **右下角独立置顶品牌弹窗**（自动识别网易 / QQ / 阿里 / Gmail / Outlook 品牌图标）并播放提示音；**点击弹窗直接恢复主窗口并打开对应新邮件**，弹窗与提示音均可在设置中独立开关。
- **高效处理：筛选、批量操作、右键菜单与快捷键**
  - 邮件列表支持 **全部 / 仅未读 / 带附件** 一键筛选、**一键全部标为已读**、**多选批量已读/未读/移动/删除**。
  - 支持 **列表右键菜单** 与常用快捷键（`Ctrl+K` 全文搜索、`↑/↓` 切换邮件、`R` 回复、`C` 写新邮件、`Delete` 删除）。
- **高性能本地存储、全文检索与缓存管理**
  - SQLite（WAL 模式）存邮件元数据与同步游标，原始 `.eml` 与附件按 `UIDVALIDITY` 代次隔离落盘缓存；设置页支持查看磁盘占用并 **一键清理缓存**。
  - 列表页增量同步邮件头（`BODY.PEEK` 不误改已读状态），点开邮件按需加载正文，支持向上/向下加载更早历史邮件。
  - 内置 **SQLite FTS5** 中英文全文搜索，支持往来邮件会话聚合（Threading）、「本地草稿」与「全部附件」聚合中心。
- **隐私安全阅读与全功能富媒体写信**
  - 邮件正文通过 `DOMPurify` + 沙箱 `iframe` 隔离渲染，严格禁用脚本执行，**默认拦截远程追踪图片**（支持单封放行或设置开启），禁止直接运行高危可执行附件，外链交由系统默认浏览器打开。
  - 写信支持 **顶部固定工具栏的富媒体编辑器**（长邮件滚动绝不截断工具栏）、**抄送 / 密送（BCC）**、**历史联系人自动补全**、**全局及按账号独立邮件签名**、**本地草稿保存/续写与防误关提醒**，回复/转发完整保留原始邮件排版样式并自动附带原邮件已缓存附件。
- **内置本地网络代理（收发一致）**
  - 支持在设置中开启本地 **HTTP / SOCKS5 代理**（如 `http://127.0.0.1:7890` / `socks5://127.0.0.1:7891`），IMAP 收信、OAuth2 授权与 SMTP 发信统一走代理隧道，方便国内网络环境下流畅使用 Gmail / Outlook。

---

## 支持的邮箱与登录方式

| 邮箱类型 | IMAP 服务器 | SMTP 服务器 | 推荐登录方式 |
| :--- | :--- | :--- | :--- |
| **QQ / Foxmail** | `imap.qq.com:993` | `smtp.qq.com:465` | 邮箱授权码 |
| **网易 163 / 126 / Yeah** | `imap.163.com:993` 等 | `smtp.163.com:465` 等 | 开启 IMAP 服务 + 客户端授权密码 |
| **腾讯企业邮** | `imap.exmail.qq.com:993` | `smtp.exmail.qq.com:465` | 客户端专用密码 |
| **阿里企业邮 / 阿里云** | `imap.qiye.aliyun.com:993` | `smtp.qiye.aliyun.com:465` | 客户端授权码 |
| **Google Gmail** | `imap.gmail.com:993` | `smtp.gmail.com:465` | 应用专用密码（推荐）或 OAuth2 |
| **Outlook / Hotmail / Live** | `outlook.office365.com:993` | `smtp-mail.outlook.com:587` | 浏览器 OAuth2（XOAUTH2） |
| **Apple iCloud** | `imap.mail.me.com:993` | `smtp.mail.me.com:587` | App 专用密码 |
| **Yahoo Mail** | `imap.mail.yahoo.com:993` | `smtp.mail.yahoo.com:465` | App Password |
| **自定义邮局** | 手动填写 | 手动填写 | 密码 / 授权码 |

---

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl + K` | 聚焦全文搜索框（支持中英文主题、发件人、摘要检索） |
| `↑` / `↓` | 在当前邮件列表中切换上一封 / 下一封邮件 |
| `C` | 打开写新邮件窗口 |
| `R` | 回复当前打开的邮件 |
| `Delete` | 删除当前选中的邮件 |
| `Ctrl + Enter` | 在写信窗口中快捷发送邮件 |
| `Esc` | 关闭当前弹窗（写信窗口有未保存修改时自动提醒防丢稿） |

---

## 技术栈

- **桌面框架**：Tauri 2.0（Windows WebView2 / 原生系统托盘 / 原生文件对话框）
- **核心引擎（Rust）**：`tokio`、`async-imap`、`lettre`、`mail-parser`、`tokio-rustls`、`reqwest`、`rusqlite`（bundled + FTS5）、`keyring`
- **前端界面**：React 19 + TypeScript + Vite 6 + Tailwind CSS v4 + `@tanstack/react-virtual` + `DOMPurify` + `lucide-react`

---

## 项目目录结构

```text
email/
├── DESIGN.md                  # 架构与分阶段设计文档
├── public/                    # 静态资源（矢量 Logo、新邮件提示音）
├── src/                       # React + TypeScript 前端源码
│   ├── api/client.ts          # Tauri IPC 强类型封装
│   ├── components/
│   │   ├── AddAccountModal.tsx    # 添加/编辑账号弹窗（自动发现 / OAuth2 原地重授 / 授权码）
│   │   ├── ComposeModal.tsx       # 写信 / 回复 / 转发（密送 / 联系人联想 / 按账号签名 / 草稿 / 防误关）
│   │   ├── MailReader.tsx         # 安全沙箱阅读器、会话时间线、远程图片拦截与附件交互
│   │   ├── NotifyPopup.tsx        # 右下角独立置顶新邮件品牌弹窗（点击直达对应邮件）
│   │   ├── RichTextEditor.tsx     # 顶部固定工具栏的富媒体正文编辑器
│   │   ├── SettingsModal.tsx      # 开机自启、提醒开关、检查频率、配置加密导出/导入、签名与代理设置
│   │   └── TitleBar.tsx           # 自定义无边框纯白标题栏（拖拽 / 最大化 / 隐藏托盘）
│   └── utils/mailHtml.ts      # HTML 安全清洗与样式保留
└── src-tauri/                 # Tauri 2.0 + Rust 后端源码
    ├── tauri.conf.json        # 窗口、图标与中文安装包配置
    └── src/
        ├── lib.rs             # Tauri 入口、系统托盘、独立提醒弹窗与命令注册
        ├── commands/mod.rs    # IPC 命令实现（同步、批量操作、草稿、联系人、自启、缓存清理）
        ├── core/
        │   ├── providers.rs   # 国内外主流邮箱预设与自动发现
        │   ├── keyring.rs     # 系统凭据管理器加密读写
        │   ├── proxy.rs       # HTTP CONNECT / SOCKS5 代理隧道
        │   ├── oauth.rs       # OAuth2.0 PKCE 浏览器授权、并发刷新锁与密钥加密存储
        │   ├── imap.rs        # IMAP 增量同步、严格 OK 校验、UIDVALIDITY 保护、批量 UID 操作
        │   ├── idle.rs        # 后台实时推送长连接与远端删信对账
        │   ├── smtp.rs        # SMTP 异步发信（支持密送、多附件、XOAUTH2 与代理隧道）
        │   └── mime.rs        # MIME 容错解析、Reply-To 提取、乱码处理与 cid 内嵌图替换
        └── storage/db.rs      # SQLite WAL 模式、Schema 迁移、FTS5 索引、本地草稿与回归测试
```

---

## 本地开发与打包

### 环境要求
- Node.js 20+
- Rust 工具链（`stable-x86_64-pc-windows-msvc`）
- Windows：Visual Studio C++ Build Tools（MSVC + Windows SDK）与 WebView2 Runtime

### 启动开发调试
```powershell
npm install
npm run tauri dev
```

### 运行前端检查与 Rust 回归测试
```powershell
npm run build
cd src-tauri; cargo test
```

### 构建生产安装包（Windows 中文安装向导）
```powershell
npm run tauri build
```
打包产物位于：
- NSIS 中文安装向导：`src-tauri/target/release/bundle/nsis/聚邮_0.4.1_x64-setup.exe`
- MSI 中文安装包：`src-tauri/target/release/bundle/msi/聚邮_0.4.1_x64_zh-CN.msi`
- 独立绿色可执行文件：`src-tauri/target/release/email-client.exe`

---

## 版本更新记录

- **v0.4.1**：修复网易 126/163 邮箱「广告邮件」被归为「垃圾邮件」导致侧栏出现两个重复「垃圾邮件」标签的问题（老库升级自动无损修正）；精简设置页版本更新卡片文案。
- **v0.4.0**：正式上线应用内自动更新与阿里云专用翻译模型适配——① 接入 `tauri-plugin-updater` + `tauri-plugin-process` + Ed25519 数字签名校验，支持启动 5 秒后后台静默检更、设置页手动「检查更新」、实时下载进度条与一键静默覆盖重启升级，内置国内加速反代更新源 `https://ff.dyxiu.cn`（提供 Cloudflare Workers 与腾讯 EdgeOne 边缘函数反代脚本）；② 原生适配阿里云百炼专业翻译模型 `qwen-mt-flash` / `qwen-mt-turbo` / `qwen-mt-plus`（`user` 角色 + `translation_options` 4 并发保序直译），并为其他不支持 `system` 角色的 OpenAI 兼容模型增加自动降级重试。
- **v0.3.9**：新增外文邮件一键翻译与单实例防多开保护——① 阅读器支持本地外文检测引导条，手动一键翻译并完整保留原邮件 HTML 排版，支持「中文译文 / 双语对照 / 查看原文」切换、SQLite 本地译文秒开缓存，内置免费免配置引擎（自动复用本地代理）并支持在设置页切换自定义 OpenAI 兼容 API（DeepSeek / 通义 / OpenAI / 本机 Ollama 离线翻译，API Key 加密存入 Windows 凭据库）；② 接入 `tauri-plugin-single-instance` 单实例保护，重复点击启动图标直接唤醒已有主窗口，彻底杜绝多开进程与重复系统托盘图标。
- **v0.3.8**：深度核验全面收口与安全加强——邮件兼容移动升级为精确字节范围 + 内容指纹校验 + 一对一副本认领（彻底杜绝丢信与重复副本）；引用原文开关纳入草稿脏检查防误发敏感内容；换服务器/删账号/清缓存全路径保护本地草稿附件并区分保留与失败计数；转发附件改用 SHA-256 独立子目录保留原始干净文件名与 Windows 保留设备名防护；禁用代理自动清洗历史敏感配置；启用主窗口严格 CSP、通知弹窗最小权限隔离与备份文件格式校验；修复会话时间线祖先关联、全部已读/批量移动视图一致性、弹窗快捷键穿透与全部附件页错误提示（18 项 Rust 单元测试全部通过）。
- **v0.3.7**：深度边界与安全收口——移动邮件回退 `UID COPY` 前服务端核实 `Message-ID` 存在性（绝不丢信且跨重启防重复副本）；并发首次打开邮件按 `message_id` 串行加锁保护附件 ID；清缓存自动保留本地草稿引用的原附件；拒绝带密码的代理 URL 防止明文凭据落库；搜索报错清空旧列表防误操作；回复完整拼接祖先 `References` 并规范化尖括号；修复长会话截断、字面 `%` 搜索转义、账号重置拦截旧头、发信后清理迟到草稿、保留富文本切换签名与设置弹窗 Tab 焦点陷阱。
- **v0.3.6**：全面稳定性与安全加固——RFC 6154 特殊文件夹属性优先识别与永久删除统一二次确认；历史回填代次校验防旧代次混入；移动失败重试防重复副本；草稿并发保存隔离、防丢字与切换发件账号自动替换签名；全部回复精确邮箱去重与带逗号显示名支持；残缺附件自动原子修复与导出长度校验；搜索防抖期拦截误操作与同步交错不卡检索；代理空地址严格拦截与 HTTPS 代理 TLS 握手；导入账号强制 TLS 发信、按账号签名随备份恢复；缓存清理防符号链接越界与真实残留统计；新增 11 项 Rust 回归测试与 13 项 Edge E2E 测试全部通过。
- **v0.3.5**：全面更换为全新多账户叠层信封品牌图标（`mail-logo.svg`），同步更新应用图标、系统托盘、任务栏、自定义标题栏与安装包。
- **v0.3.4**：全新自定义无边框标题栏与纯中文品牌名「聚邮」；开启 Rust LTO 编译期极致瘦身（体积直降 64%）；支持点击新邮件弹窗直达对应邮件；富媒体工具栏固定置顶；修复「已发送」异步归档漏显示与偶发不提醒。
- **v0.3.3**：多账号后台长连接防限流优化（多账号错峰、退避重连、可自定义后台检查频率）；修复新邮件弹窗关闭按钮无响应问题。
- **v0.3.1**：三栏分隔竖线左右自由拖动调宽；新增账号密码与配置 AES-256-GCM 加密导出与一键导入恢复。

---

## 隐私与安全说明

1. **纯本地直连**：所有邮件收发仅在你的设备与目标邮件服务商服务器之间直连完成，不经过任何第三方中转服务器。
2. **凭据零明文落库**：邮箱密码、授权码、OAuth2 Refresh Token 与 Google Client Secret 全部通过 `keyring` 加密存入 **Windows 凭据管理器（Credential Manager）**，本地 SQLite 数据库仅保存非敏感元数据。
3. **阅读与附件防护**：默认拦截外部远程追踪图片（可单封放行或按需在设置中开启），正文严格在禁用脚本的沙箱 `iframe` 中渲染，禁止直接运行 `.exe` / `.bat` / `.ps1` 等高危可执行附件。
4. **打包数据隔离**：构建生成的安装包与可执行文件仅包含程序代码与静态资源，绝不包含开发者本机的任何账号、凭据或邮件缓存（本地数据位于 `%APPDATA%\com.local.emailclient`）。
