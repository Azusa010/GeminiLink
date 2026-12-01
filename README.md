# GeminiLink

面向 **Gemini Task Mode** 的高性能本地文件与受控命令桥接器（**Rust + Tokio + Axum**），专为与 **Antigravity 双持开发** 设计。受 [Aenvo/MuseLink](https://github.com/Aenvo/MuseLink) 启发，零公网服务器、单文件二进制、内置本地控制台与防冲突锁。

## 核心特性

- **高性能单二进制（Rust + Axum + Tokio）**：极低内存占用，无 Node/Python 运行时依赖，内置单页本地控制台（`http://127.0.0.1:18790/_ui`）。
- **零公网服务器穿透**：自动拉起 `cloudflared` [Cloudflare Quick Tunnel](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/)（免账号、免域名），也支持固定域名 Named Tunnel。
- **专为 Antigravity 双持设计的防冲突机制**：
  - **SHA-256 乐观锁**：`GET /read` 返回文件 `sha256`；`POST /write` 与 `POST /patch` 支持 `expected_sha256`，若 Antigravity 在此期间修改了同一文件，自动返回 `409 Conflict` 并附带最新哈希，杜绝静默覆盖。
  - **原子写入（Atomic Write）**：通过同目录临时文件 + 原子重命名落盘，避免 Antigravity 文件监听器读到半写入状态。
  - **Git Worktree 一键隔离**：附带 `scripts/setup-worktree.ps1`，让 Antigravity 在主目录开发、Gemini Task 在独立 worktree 分支并行推进。
- **纵深安全防护**：
  - 常量时间 Bearer Token 校验与按 Token 隔离的授权目录（`roots`）。
  - 规范化路径守卫（`path_guard.rs`），拦截 `..` 路径穿越、符号链接逃逸与敏感文件（`.env`、`*.key`、`*.pem`、`.git/config` 等）。
  - 命令执行默认关闭，开启后严格校验白名单（拒绝 `&&` / `;` / `|` 等命令拼接）并自动清理敏感环境变量。
  - 全链路 JSONL 审计日志（`geminilink-audit.jsonl`）。

## 快速上手（Windows）

### 1. 获取 `geminilink.exe`

- **方式 A（本地编译）**：安装 [Rust](https://www.rust-lang.org/) 后在仓库根目录执行：
  ```powershell
  cargo build --release
  Copy-Item target\release\geminilink.exe .
  ```
- **方式 B（免本地装 Rust）**：直接推送到你的 GitHub 仓库，内置的 `.github/workflows/build-windows.yml` 会自动运行测试并打包 `geminilink-windows-x86_64.zip`。

### 2. 安装 Cloudflare Tunnel 客户端（零服务器穿透）

```powershell
winget install --id Cloudflare.cloudflared
```

### 3. 为 Antigravity 双持准备隔离 Worktree（推荐）

```powershell
.\scripts\setup-worktree.ps1 -RepoPath "C:\Projects\my-app" -BranchName "gemini/work"
```

### 4. 一键启动

```powershell
.\scripts\start-geminilink.ps1
```

启动后会自动打开 `http://127.0.0.1:18790/_ui`（仅本机可访问，公网隧道请求会被拦截），点击 **「复制连接信息」** 即可获得临时 `trycloudflare.com` 地址与 Bearer Token。

### 5. 在 Gemini 中安装配套 Skill 并开启联网

1. 在 Gemini 设置中开启 **「远程电脑联网」**。
2. 将仓库中的 `gemini-skill/` 目录上传到 Gemini 的 Skills 管理器。
3. 在 Gemini Task 对话中粘贴本地控制台生成的连接信息，即可让 Gemini 直接搜索、阅读、局部 Patch 和修改你的本地项目。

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
