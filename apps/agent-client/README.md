# GeminiLink Agent Bridge Client

Tauri 2 desktop client for the GeminiLink polling bridge.

## Stack

- Tauri 2
- SolidJS 2 + `@solidjs/web`
- solid-ui (`shadcn/ui` Solid port) + Tailwind CSS 4
- Vite + TypeScript

## Development

```bash
npm install
npm run dev
npm run build
npm run tauri dev
```

The UI expects the polling-v1 bridge contract:

- `POST /api/agent/messages`
- `GET /api/agent/events?after=<cursor>&limit=100`
- `GET /_ui/status`

If the agent endpoints do not exist yet, the client automatically enters preview mode and generates local simulated events so the interaction model can still be validated.

## Known limitations

The Tauri bridge proxy caps each response at 1 MiB. Until the polling contract can return a cursor for an oversized batch, the client cannot safely skip that batch automatically; synchronization will keep surfacing the concrete size-limit error. If this happens, reduce the batch/event payload size or clear/reset the client cursor before reconnecting.

Design target: `design/agent-bridge-design.svg`.
