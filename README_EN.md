# GeminiLink

**English** | [简体中文](README.md)

High-performance local file & allowlisted command bridge for **Gemini Task Mode**, written in **Rust (Tokio + Axum)** and built specifically for **dual-wielding Gemini Task alongside Antigravity**. Inspired by [Aenvo/MuseLink](https://github.com/Aenvo/MuseLink).

## Highlights

- **Single Native Binary (Rust + Axum + Tokio)**: No Node.js or Python runtime required on your PC; includes an embedded localhost-only Web UI (`http://127.0.0.1:18790/_ui`) that blocks tunneled requests automatically.
- **Zero-Server Tunneling**: Automatically launches `cloudflared` [Cloudflare Quick Tunnels](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/) (no account or domain needed), supports Cloudflare Named Tunnels for fixed URLs, and works seamlessly with zero-install SSH reverse tunnels (`localhost.run`).
- **Built for Antigravity Dual-Wielding**:
  - **SHA-256 Optimistic Concurrency Lock**: `GET /read` returns the file's `sha256`; `POST /write` and `POST /patch` accept `expected_sha256` and return `409 Conflict` with the latest hash if Antigravity modified the file in parallel.
  - **Atomic File Writes**: Writes to a sibling temp file and renames atomically so local IDE watchers never read partial files.
  - **One-Click Git Worktree Isolation**: Includes `scripts/setup-worktree.ps1` so Antigravity works on your main checkout while Gemini Task works on an isolated sibling `git worktree` branch.
- **Defense-in-Depth Security**:
  - Constant-time Bearer token authentication with per-token scoped roots (`read_only` supported).
  - Per-token agent event-bus scopes (`agent:read` / `agent:write`), independent of directory roots and command-execution authorization.
  - Canonicalized `PathGuard` blocking `..` traversal, symlink escapes, and sensitive files (`.env`, `*.key`, `*.pem`, `.git/config`, SSH keys).
  - Command execution is **disabled by default**; when enabled, enforces a prefix allowlist (blocking shell chaining operators `&&`, `;`, `|`), or supports explicit `"exec_allowlist": ["*"]` opt-in for full-auto execution, while stripping secret environment variables and enforcing timeouts.
  - Full JSONL audit trail (`geminilink-audit.jsonl`).
  - Agent event JSONL (`geminilink-events.jsonl`): the newest 1000 events are restored after a restart, and cursors keep increasing.

## Quick Start (Windows)

### 1. Build or Download `geminilink.exe`

```powershell
cargo build --release
Copy-Item target\release\geminilink.exe .
```
Or download the pre-built artifact from [GitHub Actions](https://github.com/Azusa010/GeminiLink/actions).

### 2. Install Cloudflare Tunnel (No VPS Needed)

```powershell
winget install --id Cloudflare.cloudflared
```

> **Built-in SSH Tunnel Mode (no `cloudflared` needed; avoids `trycloudflare.com` blocks / HTTP 429)**: Includes keepalive & automatic reconnect:
> ```powershell
> .\scripts\start-geminilink.ps1 -UseSshTunnel
> ```
> You can also set `"tunnel.mode": "ssh"` in `geminilink.json` or pass `--tunnel-mode ssh`.

### 3. Optional: Create an Isolated Git Worktree for Dual-Wielding

```powershell
.\scripts\setup-worktree.ps1 -RepoPath "C:\Projects\my-app" -BranchName "gemini/work"
```

### 4. Launch GeminiLink

```powershell
.\scripts\start-geminilink.ps1
```

Your browser will open `http://127.0.0.1:18790/_ui`. Copy the connection block from the dashboard.

### 5. Connect from Gemini Task Mode

1. In Gemini Web, enable **Settings → Task settings → Network access for remote computer**.
2. Upload the `gemini-skill/` folder in Gemini's Skills Manager.
3. Paste your `GEMINILINK_URL` and `GEMINILINK_TOKEN` into a Gemini Task chat.

## Agent Bridge (polling-v1)

The Tauri desktop client in `apps/agent-client` uses polling-v1: user messages are submitted to `POST /api/agent/messages`, while clients and agents share the cursor-based event stream at `GET /api/agent/events?after=<cursor>&limit=100`. Gemini Task can poll that stream through the CLI in `gemini-skill` and append assistant replies or operation progress with `POST /api/agent/events`.

The event stream is stored as local JSONL (default `geminilink-events.jsonl`, override with `agent_event_log_path`). Each event is one JSON object per line, the same shape as the audit log, and the first line records the next cursor (`{"record":"cursor","next_seq":N}`). GeminiLink keeps the newest 1000 events in memory and in that file. A rewrite moves the current file to `.bak` and then puts the new file in place; if that fails, the previous file is restored. If an existing log cannot be read, the process exits instead of starting from an empty stream. A failed write returns an error and does not advance the cursor. Per-event limits and poll pages are unchanged: default `limit=100`, maximum 200 events, and 768 KiB per batch.

After a restart the retained events are loaded again and new sequence numbers continue after the highest cursor already assigned. A desktop client that polls from cursor `0` receives that recent session and rebuilds the timeline. A client that already holds a cursor only receives events past it. When the retained window has moved past the client's cursor, the response sets `reset` to true and includes the events that are still available. Agents can use `after=latest` to skip retained history when a task starts and anchor their cursor at the current tip. Optional token `scopes` split bus access: `agent:read` may poll `GET /api/agent/events`, and `agent:write` is required for `POST /api/agent/messages` and `POST /api/agent/events` (write also includes read). Tokens that omit `scopes` stay read-write. Read-only tokens can be shared with observers; tokens that can write the bus should still be given only to trusted clients. GeminiLink does not embed an LLM: it provides the authenticated queue/event bridge, while a Gemini Task using the skill performs the actual reasoning and workspace operations.

## License

[MIT](LICENSE)
