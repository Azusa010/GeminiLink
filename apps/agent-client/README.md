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

## Event stream

The server keeps the newest 1000 agent events in `geminilink-events.jsonl` and loads them again when GeminiLink restarts. A client that reconnects from cursor `0` receives that recent session and rebuilds the timeline. Sequence numbers continue from the last assigned cursor, so events published after the restart stay ahead of cursors the client has already consumed. If the retained window has moved past the client's cursor, the server responds with `reset: true` and the events it still has.

## Known limitations

GeminiLink does not embed an LLM: a Gemini Task using `gemini-skill` must poll the stream and write assistant/operation events back for live conversations to progress. Operation output and event batches are bounded server-side so normal batches stay below the Tauri proxy's 1 MiB response limit.

Design target: `design/agent-bridge-design.svg`.
