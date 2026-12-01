import { createSignal, onCleanup, Show } from "solid-js"
import "./App.css"

import { AGENT_API, apiFetch, configureNativeBridge, createRecentEventCache, defaultBaseUrl, isMissingEndpoint, normalizeBaseUrl, nowIso, uid } from "@ui/lib/bridge"
import { consoleDescription, consoleLabel } from "@ui/lib/consoleCopy"
import type { BridgeConfig, BridgeMode, BridgeStatus, ChatItem } from "@ui/lib/types"
import { ChatTimeline } from "./components/ChatTimeline"
import { Composer } from "./components/Composer"
import { Inspector } from "./components/Inspector"
import { ConnectionWizard } from "./components/ConnectionWizard"
import { SettingsDialog } from "./components/SettingsDialog"
import { OperationsSummary, Sidebar } from "./components/Sidebar"
import { StatusPill } from "./components/StatusPill"
import { Button } from "@ui/components/ui/button"

const STORAGE_KEY = "geminilink.agent-client.config"

function loadConfig(): BridgeConfig {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) || "{}") as Partial<BridgeConfig>
    return {
      baseUrl: normalizeBaseUrl(parsed.baseUrl || defaultBaseUrl()),
      token: parsed.token || "",
    }
  } catch {
    return { baseUrl: defaultBaseUrl(), token: "" }
  }
}

function seededItems(): ChatItem[] {
  return [
    {
      id: uid("assistant"),
      type: "message",
      role: "assistant",
      content: "GeminiLink Agent Bridge 已就绪。这里会显示 Agent 消息、文件操作、patch、search、exec 和冲突状态。",
      created_at: nowIso(),
      status: "preview",
    },
    {
      id: uid("operation"),
      type: "operation",
      role: "assistant",
      content: "桥接等待中",
      created_at: nowIso(),
      operation: {
        action: "bridge",
        target: "/api/agent/events",
        status: "submitted",
        summary: "等待 Gemini Task Mode 接管",
        detail: "后端接口就绪后会通过 cursor 轮询同步事件；未就绪时可在预览模式验证交互。",
      },
      status: "preview",
    },
  ]
}

function toChatItem(raw: unknown): ChatItem | null {
  if (!raw || typeof raw !== "object") return null
  const event = raw as Record<string, unknown>
  if (event.type === "operation") {
    const operation = typeof event.operation === "object" && event.operation ? event.operation as ChatItem["operation"] : undefined
    return {
      id: String(event.id || uid("operation")),
      type: "operation",
      role: "assistant",
      content: String(operation?.summary || event.content || "Agent operation"),
      created_at: String(event.created_at || nowIso()),
      status: String(operation?.status || event.status || "ok"),
      operation,
    }
  }
  if (event.type === "message" || event.role) {
    return {
      id: String(event.id || uid("message")),
      type: "message",
      role: event.role === "user" ? "user" : "assistant",
      content: String(event.content || ""),
      created_at: String(event.created_at || nowIso()),
      status: String(event.status || "ok"),
    }
  }
  return null
}

function App() {
  const [config, setConfig] = createSignal<BridgeConfig>(loadConfig())
  const [mode, setMode] = createSignal<BridgeMode>("checking")
  const [status, setStatus] = createSignal<BridgeStatus | null>(null)
  const [items, setItems] = createSignal<ChatItem[]>([])
  const [cursor, setCursor] = createSignal("0")
  const [paused, setPaused] = createSignal(false)
  const [notice, setNotice] = createSignal("")
  let timer: number | undefined
  let previewSeeded = false
  let pollingInFlight = false
  let configurationError = ""
  const [streamGapNotice, setStreamGapNotice] = createSignal("")
  const [opsOpen, setOpsOpen] = createSignal(false)
  const seenEvents = createRecentEventCache()

  function patchItem(id: string, patch: Partial<ChatItem>) {
    setItems((list) => list.map((item) => item.id === id ? { ...item, ...patch } : item))
  }

  function append(item: ChatItem) {
    setItems((list) => [...list, item])
  }

  function enterPreview(message = "Agent API 尚未在 GeminiLink 后端实现，当前进入前端预览模式；发送消息会生成本地模拟事件。") {
    setMode("preview")
    setNotice(message)
    if (!previewSeeded) {
      previewSeeded = true
      setItems((list) => [...list, ...seededItems()])
      window.setTimeout(() => {
        if (mode() !== "preview") return
        append({
          id: uid("assistant"),
          type: "message",
          role: "assistant",
          content: "我已进入预览模式。你可以先验证会话、输入、操作卡片和轮询界面；接入后端后这里会变成真实 Agent 事件流。",
          created_at: nowIso(),
          status: "preview",
        })
      }, 350)
    }
  }

  function enterLive(message = "") {
    if (mode() !== "live") {
      previewSeeded = false
      setItems((list) => list.filter((item) => item.status !== "preview"))
      setMode("live")
    }
    setNotice(message)
  }

  async function refreshStatus() {
    try {
      const data = await apiFetch<BridgeStatus>(config(), AGENT_API.status)
      setStatus(data)
    } catch {
      setStatus(null)
    }
  }

  function hashText(value: string) {
    let hash = 5381
    for (let index = 0; index < value.length; index += 1) hash = ((hash << 5) + hash + value.charCodeAt(index)) >>> 0
    return hash.toString(36)
  }

  function eventKey(raw: unknown) {
    if (raw && typeof raw === "object" && "id" in raw) return `${config().baseUrl}:id:${String((raw as { id: unknown }).id)}`
    const serialized = JSON.stringify(raw)
    return `${config().baseUrl}:event:${serialized.length}:${hashText(serialized)}`
  }

  type PollResult = { kind: "live" | "preview" | "paused" | "error"; message?: string }

  async function pollOnce(): Promise<PollResult> {
    if (paused()) return { kind: "paused" }
    try {
      let streamReset = false
      let hasMore = false
      let pages = 0
      do {
        const data = await apiFetch<{
          cursor?: string | number
          events?: unknown[]
          has_more?: boolean
          reset?: boolean
        }>(
          config(),
          `${AGENT_API.events}?after=${encodeURIComponent(cursor())}&limit=100`,
        )
        if (data.reset && !streamReset) {
          streamReset = true
          setStreamGapNotice("事件流发生断档：部分离线期间的事件已被服务端淘汰，当前显示的是可恢复的最近事件。")
          setItems([])
          seenEvents.clear()
        }
        if (data.cursor !== undefined) setCursor(String(data.cursor))
        const converted = (data.events || [])
          .filter((raw) => seenEvents.add(eventKey(raw)))
          .map(toChatItem)
          .filter((item): item is ChatItem => Boolean(item))
        if (converted.length) setItems((list) => [...list, ...converted])
        hasMore = data.has_more === true
        pages += 1
      } while (hasMore && pages < 10 && !paused())
      return { kind: "live" }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error)
      return { kind: isMissingEndpoint(error) ? "preview" : "error", message }
    }
  }

  async function pollCycle() {
    if (paused() || pollingInFlight) return
    pollingInFlight = true
    try {
      await refreshStatus()
      const result = await pollOnce()
      if (result.kind === "paused" || paused()) return
      if (result.kind === "live") enterLive(result.message)
      else if (result.kind === "preview") enterPreview()
      else {
        setMode("offline")
        const syncNotice = result.message ? `Bridge 同步失败：${result.message}` : "无法连接 Bridge。请确认 geminilink 正在运行，并检查 URL/token。"
        setNotice(configurationError ? `${configurationError}；${syncNotice}` : syncNotice)
      }
    } finally {
      pollingInFlight = false
    }
  }

  function stopPolling() {
    if (timer !== undefined) window.clearInterval(timer)
    timer = undefined
  }

  function startPolling() {
    stopPolling()
    void pollCycle()
    timer = window.setInterval(() => void pollCycle(), 2000)
  }

  async function configureAndStart() {
    try {
      await configureNativeBridge(config())
      configurationError = ""
    } catch (error) {
      configurationError = `Bridge 配置无效：${error instanceof Error ? error.message : String(error)}`
      setMode("offline")
      setNotice(configurationError)
    }
    startPolling()
  }

  function reconnect() {
    setMode("checking")
    setNotice("")
    void configureAndStart()
  }

  function saveConfig(next: BridgeConfig) {
    const normalized = { baseUrl: normalizeBaseUrl(next.baseUrl), token: next.token.trim() }
    if (normalized.baseUrl !== config().baseUrl) {
      setCursor("0")
      seenEvents.clear()
      setStreamGapNotice("")
    }
    localStorage.setItem(STORAGE_KEY, JSON.stringify(normalized))
    setConfig(normalized)
    void configureNativeBridge(normalized).then(() => {
      configurationError = ""
    }).catch((error: unknown) => {
      configurationError = `Bridge 配置无效：${error instanceof Error ? error.message : String(error)}`
      setMode("offline")
      setNotice(configurationError)
    })
  }

  async function sendMessage(content: string) {
    const id = uid("user")
    seenEvents.add(`${config().baseUrl}:id:${id}`)
    append({ id, type: "message", role: "user", content, created_at: nowIso(), status: mode() === "preview" ? "preview" : "sending" })

    if (mode() === "preview") {
      window.setTimeout(() => append({
        id: uid("operation"),
        type: "operation",
        role: "assistant",
        content: "预览操作",
        created_at: nowIso(),
        status: "preview",
        operation: {
          action: "exec",
          target: "git status --short",
          status: "completed",
          summary: "模拟执行 git status",
          detail: "预览模式生成的操作卡片，不会触碰真实文件系统。",
          duration_ms: 84,
          output: "On branch devin/agent-client\nnothing to commit",
        },
      }), 450)
      window.setTimeout(() => append({
        id: uid("assistant"),
        type: "message",
        role: "assistant",
        content: `预览回复：已收到“${content}”。真实后端接入后，这条消息会进入 Gemini Task Mode 队列，并由轮询事件流返回执行过程。`,
        created_at: nowIso(),
        status: "preview",
      }), 900)
      return
    }

    try {
      await apiFetch(config(), AGENT_API.send, {
        method: "POST",
        body: JSON.stringify({ id, role: "user", content, created_at: nowIso(), client: "tauri-solid-shadcn" }),
      })
      patchItem(id, { status: "submitted" })
    } catch (error) {
      patchItem(id, { status: "failed" })
      if (isMissingEndpoint(error)) enterPreview()
      else setNotice("消息发送失败：Bridge 不可达或 token 无效。")
    }
  }

  function togglePaused() {
    const next = !paused()
    setPaused(next)
    if (next) {
      stopPolling()
      setMode("paused")
    } else {
      setMode("checking")
      startPolling()
    }
  }

  void configureAndStart()
  onCleanup(() => stopPolling())

  return (
    <div class="editorial-app h-screen overflow-hidden font-sans antialiased">
      <div class="relative z-10 flex h-full min-h-0 flex-col">
        <header class="flex h-[72px] shrink-0 items-center justify-between gap-3 px-4 min-[980px]:px-5 xl:px-8">
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div class="brand-gradient grid size-10 shrink-0 place-items-center rounded-full border-2 border-white/80 text-white shadow-[4px_5px_0_rgba(0,0,0,.25)]">
              <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 2c.7 5.2 2.1 6.5 10 7-7.9.5-9.3 1.8-10 7-.7-5.2-2.1-6.5-10-7 7.9-.5 9.3-1.8 10-7Z" /></svg>
            </div>
            <div class="min-w-0">
              <div class="truncate text-lg font-black tracking-tight text-white">GeminiLink</div>
              <div class="hidden truncate font-mono text-[10px] font-bold uppercase tracking-[0.16em] text-white/70 sm:block">{config().baseUrl}</div>
            </div>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <Button variant="ghost" size="sm" class="editorial-button h-9 px-3 text-xs font-black" onClick={togglePaused}>{paused() ? "恢复轮询" : "暂停轮询"}</Button>
            <Button variant="ghost" size="sm" class="editorial-button hidden h-9 px-3 text-xs font-black sm:inline-flex" onClick={reconnect}>重新连接</Button>
            <Button variant="ghost" size="sm" class="editorial-button h-9 px-3 text-xs font-black min-[980px]:hidden" onClick={() => setOpsOpen(true)}>运维信息</Button>
            <ConnectionWizard config={config()} onSave={saveConfig} onReconnect={reconnect} />
            <SettingsDialog config={config()} onSave={saveConfig} onReconnect={reconnect} />
          </div>
        </header>

        <div class="grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)] gap-3 px-4 pb-4 min-[980px]:grid-cols-[minmax(260px,0.84fr)_minmax(0,1.16fr)] min-[980px]:gap-4 min-[980px]:px-5 min-[980px]:pb-5 xl:gap-6 xl:px-8 xl:pb-7">
          <div data-operations-column class="ops-column hidden min-h-0 min-w-0 flex-col gap-3 min-[980px]:flex">
            <OperationsSummary mode={mode()} status={status()} cursor={cursor()} polling={!paused()} />
            <Sidebar mode={mode()} status={status()} cursor={cursor()} polling={!paused()} />
            <Inspector status={status()} mode={mode()} cursor={cursor()} polling={!paused()} />
          </div>

          <main class="hard-card flex min-h-0 min-w-0 flex-col overflow-hidden rounded-[38px] bg-[var(--paper)] text-[var(--ink)]">
            <div class="flex shrink-0 items-start justify-between gap-4 border-b-2 border-[var(--line)] px-5 py-4 sm:px-7">
              <div class="min-w-0">
                <div class="w-fit bg-[var(--user-bg)] px-2.5 py-1 font-mono text-[10px] font-black uppercase tracking-[0.16em] text-[var(--user-text)]">{consoleLabel(mode())}</div>
                <h2 class="editorial-display mt-2 truncate text-4xl font-extrabold">Agent wake</h2>
                <p class="mt-1 truncate text-xs font-semibold text-[var(--muted)]">{consoleDescription(mode())}</p>
              </div>
              <StatusPill mode={mode()} class="mt-1 shrink-0" />
            </div>
            <ChatTimeline items={items()} notice={notice()} gapNotice={streamGapNotice()} onDismissGap={() => setStreamGapNotice("")} />
            <Composer disabled={mode() === "offline" || mode() === "checking"} onSend={sendMessage} />
          </main>
        </div>

        <Show when={opsOpen()}>
          <div data-operations-drawer class="fixed inset-0 z-50 bg-black/55 min-[980px]:hidden" onClick={() => setOpsOpen(false)}>
            <div class="absolute right-0 top-0 flex h-full w-[min(440px,94vw)] flex-col gap-3 overflow-y-auto border-l-2 border-[var(--line)] bg-[var(--paper)] p-4 text-[var(--ink)]" onClick={(event) => event.stopPropagation()}>
              <div class="flex shrink-0 items-center justify-between gap-3">
                <div>
                  <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">OPERATIONS</div>
                  <div class="editorial-display text-2xl font-extrabold">运维信息</div>
                </div>
                <button type="button" class="editorial-button px-2.5 py-1.5 text-xs font-black" onClick={() => setOpsOpen(false)}>关闭</button>
              </div>
              <OperationsSummary mode={mode()} status={status()} cursor={cursor()} polling={!paused()} />
              <Inspector status={status()} mode={mode()} cursor={cursor()} polling={!paused()} class="max-h-none shadow-none" />
            </div>
          </div>
        </Show>
      </div>
    </div>
  )
}

export default App
