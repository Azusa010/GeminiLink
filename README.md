# GeminiLink

[English](README_EN.md) | **简体中文**

面向 **Gemini Task Mode** 的高性能本地文件与受控命令桥接器（**Rust + Tokio + Axum**），专为与 **Antigravity 双持开发** 设计。受 [Aenvo/MuseLink](https://github.com/Aenvo/MuseLink) 启发，零公网服务器、单文件二进制、内置本地控制台与防冲突锁。

## 核心特性

- **高性能单二进制（Rust + Axum + Tokio）**：零 Node/Python 运行时依赖，极低内存占用，内置单页本地控制台（`http://127.0.0.1:18790/_ui`，自动拦截经公网隧道转发的访问）。
- **零公网服务器穿透**：内置 `cloudflared` [Cloudflare Quick Tunnel](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/)（免账号、免域名），支持固定域名 Named Tunnel，也兼容 Windows 自带 SSH 隧道（`localhost.run`）作为零配置备选。
- **专为 Antigravity 双持设计的防冲突机制**：
  - **SHA-256 乐观锁**：`GET /read` 返回文件 `sha256`；`POST /write` 与 `POST /patch` 支持 `expected_sha256`，若 Antigravity 在此期间修改了同一文件，服务端返回 `409 Conflict` 并附带最新哈希，杜绝静默覆盖。
  - **原子写入（Atomic Write）**：通过同目录临时文件 + 原子重命名落盘，避免本地 IDE 文件监听器读到半写入状态。
  - **Git Worktree 一键隔离**：附带 `scripts/setup-worktree.ps1`，让 Antigravity 在主目录开发、Gemini Task 在独立 worktree 分支并行推进。
- **纵深安全防护**：
  - 常量时间 Bearer Token 校验与按 Token 隔离的授权目录（`roots`）。
  - Agent 事件总线按 Token 划分 `agent:read` / `agent:write`，与目录授权和命令执行授权彼此独立。
  - 规范化路径守卫（`path_guard.rs`），拦截 `..` 路径穿越、符号链接逃逸与敏感文件（`.env`、`*.key`、`*.pem`、`.git/config` 等）。
  - 命令执行默认关闭；开启后支持前缀白名单（默认拒绝 `&&` / `;` / `|` 拼接），也支持在信任本机环境时显式配置 `"exec_allowlist": ["*"]` 放行全自动命令执行，并自动清理敏感环境变量。
  - 全链路 JSONL 审计日志（`geminilink-audit.jsonl`）。
  - Agent 事件流 JSONL（`geminilink-events.jsonl`）：保留最近 1000 条，重启后恢复，cursor 继续单调递增。

## 快速上手（Windows）

### 1. 获取 `geminilink.exe`

- **方式 A（本地编译）**：安装 [Rust](https://www.rust-lang.org/) 后在仓库根目录执行：
  ```powershell
  cargo build --release
  Copy-Item target\release\geminilink.exe .
  ```
- **方式 B（GitHub Actions 自动构建）**：在 [Actions](https://github.com/Azusa010/GeminiLink/actions) 页面直接下载自动构建好的 `geminilink-windows-x86_64.zip`。

### 2. 准备公网隧道（无需购买服务器）

推荐安装 `cloudflared`：
```powershell
winget install --id Cloudflare.cloudflared
```

> **内置 SSH 隧道模式（推荐，免装 `cloudflared` / 避免 `trycloudflare.com` 被拦或 429）**：支持自动心跳保活与断线重连，直接启动即可：
> ```powershell
> .\scripts\start-geminilink.ps1 -UseSshTunnel
> ```
> 也可在 `geminilink.json` 中把 `"tunnel.mode"` 设为 `"ssh"`，或运行 `.\geminilink.exe --tunnel-mode ssh`。

### 3. 为 Antigravity 双持准备隔离 Worktree（推荐）

```powershell
.\scripts\setup-worktree.ps1 -RepoPath "C:\Projects\my-app" -BranchName "gemini/work"
```

### 4. 一键启动

```powershell
.\scripts\start-geminilink.ps1
```

启动后会自动打开 `http://127.0.0.1:18790/_ui`，点击 **「复制连接信息」** 即可获得公网隧道地址与 Bearer Token。

### 5. 在 Gemini 中启用联网并安装 Skill

1. 打开 Gemini 网页版：**设置 → 任务设置 → 开启「远程电脑网络访问」**。
2. 将仓库中的 `gemini-skill/` 目录上传到 Gemini 的 Skills 管理器。
3. 在 Gemini Task 对话中粘贴连接信息，即可让 Gemini 直接搜索、阅读、局部 Patch 和修改你的本地项目。

## HTTP API 速览

| 方法与路径 | 说明 |
| :--- | :--- |
| `GET /health` | 健康检查与设备名 |
| `GET /roots` | 查看当前 Token 授权的目录列表 |
| `GET /list?root=&path=` | 列举目录内容 |
| `GET /read?root=&path=` | 读取文件内容，返回 `sha256` 与 `mtime_ms` |
| `POST /write` | 原子写入文件（支持 `expected_sha256` 乐观锁） |
| `POST /patch` | 精准局部替换（支持 `expected_sha256` 乐观锁） |
| `POST /mkdir` | 创建目录 |
| `POST /search` | 文件名或全文检索（自动跳过 `.git`/`node_modules`/`target`） |
| `POST /exec` | 提交白名单命令（默认关闭） |
| `GET /exec/:job_id` | 查询异步命令输出与状态 |
| `POST /exec/:job_id/cancel` | 终止正在运行的命令 |
| `POST /api/agent/messages` | Agent 客户端提交 `role=user` 消息（需要 `agent:write`） |
| `GET /api/agent/events` | 按 cursor 轮询共享 Agent 事件流（`agent:read` 即可） |
| `POST /api/agent/events` | Agent 追加 assistant 消息或 operation 事件（需要 `agent:write`） |

## Agent Bridge（polling-v1）

`apps/agent-client` 中的 Tauri 桌面客户端使用 polling-v1 协议显示 ChatGPT 式时间线：客户端把用户消息写入 `/api/agent/messages`，再轮询 `/api/agent/events?after=<cursor>&limit=100`。Gemini Task 通过 `gemini-skill` 中的 CLI 轮询同一事件流、执行文件/命令操作，并用 `POST /api/agent/events` 把 assistant 回复和 operation 状态写回客户端。

- 事件流写入本地 JSONL（默认 `geminilink-events.jsonl`，可用 `agent_event_log_path` 修改）。事件本身与审计日志一样是一行一条 JSON；文件首行另外记录下一次要分配的 cursor（`{"record":"cursor","next_seq":N}`）。内存和文件都只保留最近 1000 条。替换时先把当前文件改名为 `.bak`，再把写好的新文件就位；失败会恢复旧文件。现有日志读不出来时进程会退出，避免把历史覆盖成空流。写入失败时接口返回错误，cursor 不会前进。单条消息、operation 以及每次轮询的批量大小限制不变（默认 `limit=100`，最大 200 条，单批 768 KiB）。
- 服务重启后从该文件恢复最近 1000 条事件。cursor 从已分配的最大序号之后继续递增，已持有旧 cursor 的客户端会继续收到更新的事件。桌面客户端从 `after=0` 重新轮询时会收到这段最近会话并重建时间线。保留窗口已经滑过客户端 cursor 时，响应里的 `reset` 为 true，并带回仍保留的事件。
- cursor 是单调递增整数；响应包含 `has_more`、`reset`、`oldest_cursor` 和 `latest_cursor`。`after=latest` 用于新 Agent 跳过已保留的历史，避免把旧指令当作新任务执行。
- 事件和批量响应都有大小上限，operation 的 `output/detail/summary` 会自动截断，避免单批响应超过桌面客户端代理限制。
- Token 用可选字段 `scopes` 控制事件总线：`agent:read` 只能 `GET /api/agent/events` 观察时间线；`agent:write` 才能 `POST /api/agent/messages` 与 `POST /api/agent/events`（写入同时包含读取）。未声明 `scopes` 的现有 token 仍为读写。只读 token 可以发给观察端；带 `agent:write` 的 token 仍只应发给可信客户端。
- GeminiLink 本身不内置 LLM；它提供可靠队列/事件总线，真正的推理与操作由使用 `gemini-skill` 的 Gemini Task 完成。

## License

[MIT](LICENSE)
