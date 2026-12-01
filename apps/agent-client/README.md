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

When these endpoints are available, the client enters live mode. Older GeminiLink servers without the agent endpoints automatically enter preview mode and generate local simulated events so the interaction model can still be validated.

## Known limitations

The server-side event stream is an in-memory bounded bus (newest 1000 events) and is cleared when GeminiLink restarts. GeminiLink does not embed an LLM: a Gemini Task using `gemini-skill` must poll the stream and write assistant/operation events back for live conversations to progress. Operation output and event batches are bounded server-side so normal batches stay below the Tauri proxy's 1 MiB response limit.

Design target: `design/agent-bridge-design.svg`.
