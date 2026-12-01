---
name: geminilink
description: Connect Gemini Task Mode to your authorized local Windows/macOS/Linux workspace via GeminiLink (Cloudflare Tunnel + Bearer Token) to safely search, read, patch, write files with SHA-256 conflict protection, and run allowlisted local commands alongside Antigravity.
---

# GeminiLink Remote Workspace Skill

Use this skill whenever the user provides a `GEMINILINK_URL` and `GEMINILINK_TOKEN` (or asks to inspect/edit files on their local PC via GeminiLink).

## Prerequisites

- The user must have **Remote Computer Internet Access** enabled in Gemini settings so the sandbox can reach their Cloudflare Tunnel HTTPS URL.
- Export or pass `GEMINILINK_URL` and `GEMINILINK_TOKEN` to `scripts/geminilink_cli.py`. Never echo the full token back in chat responses.

## Agent Bridge Chat Protocol (polling-v1)

Use this when the user is driving you from the GeminiLink Agent desktop client rather than typing directly in Gemini chat.

1. On the first poll of a new Gemini Task, establish a fresh cursor with `--after latest` so retained historical instructions are not replayed:
   ```bash
   python3 scripts/geminilink_cli.py agent-events --after latest --limit 1
   ```
2. Persist the returned `cursor` in the task's working state and use it for every subsequent poll:
   ```bash
   python3 scripts/geminilink_cli.py agent-events --after <cursor> --limit 100
   ```
   Only use `--after 0` when the user explicitly asks to inspect history; never treat historical events from `0` as new instructions.
3. Treat events with `type="message"` and `role="user"` as user instructions. Do not act on your own `role="assistant"` events.
4. Before performing workspace operations, append an operation event so the desktop timeline shows what you are doing:
   ```bash
   python3 scripts/geminilink_cli.py agent-operation \
     --action read --target src/app.ts --status running \
     --summary "Reading src/app.ts"
   ```
5. After each file/command operation, append another operation event with `completed`, `failed`, or `conflict` and include a concise `output` or `detail` when useful.
6. Send the final user-facing response as an assistant message:
   ```bash
   python3 scripts/geminilink_cli.py agent-reply --content "完成了：..."
   ```
7. Event IDs may be supplied with `--id` for idempotent retries. The server deduplicates repeated IDs and bounds large operation output automatically.

## Safe Dual-Wielding Workflow (with Antigravity)

1. **Verify connectivity and discover authorized roots**:
   ```bash
   python3 scripts/geminilink_cli.py health
   python3 scripts/geminilink_cli.py roots
   ```
2. **Always read before editing** to obtain the current `sha256`:
   ```bash
   python3 scripts/geminilink_cli.py read --root workspace --path src/app.ts
   ```
3. **Prefer `patch` over full-file `write`**, and **always pass `--expected-sha256`**:
   ```bash
   python3 scripts/geminilink_cli.py patch \
     --root workspace \
     --path src/app.ts \
     --expected-sha256 <sha256_from_read> \
     --find "old_code()" \
     --replace "new_code()"
   ```
4. **Handle `409 Conflict` safely**:
   - If the server returns HTTP `409 Conflict`, Antigravity (or the user) modified that file after your last read.
   - Do **not** drop `--expected-sha256` to force-overwrite. Re-run `read`, inspect the new content, merge your edit cleanly, and retry with the new `sha256`.
5. **Creating new files or directories**:
   ```bash
   python3 scripts/geminilink_cli.py mkdir --root workspace --path src/utils
   python3 scripts/geminilink_cli.py write --root workspace --path src/utils/helper.ts --content-file /tmp/helper.ts
   ```
6. **Searching the workspace**:
   ```bash
   python3 scripts/geminilink_cli.py search --root workspace --query "Router" --content
   ```
7. **Running allowlisted commands** (only if `allow_exec: true` on the user's token):
   ```bash
   python3 scripts/geminilink_cli.py exec --root workspace --command "git status" --wait
   ```
