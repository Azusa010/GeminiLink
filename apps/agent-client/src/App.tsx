import { createSignal, onCleanup } from "solid-js"
import "./App.css"

import { AGENT_API, apiFetch, defaultBaseUrl, isMissingEndpoint, normalizeBaseUrl, nowIso, uid } from "@ui/lib/bridge"
import type { BridgeConfig, BridgeMode, BridgeStatus, ChatItem } from "@ui/lib/types"
import { ChatTimeline } from "./components/ChatTimeline"
import { Composer } from "./components/Composer"
import { Inspector } from "./components/Inspector"
import { SettingsDialog } from "./components/SettingsDialog"
import { Sidebar } from "./components/Sidebar"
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
      status: "ok",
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
  const [items, setItems] = createSignal<ChatItem[]>(seededItems())
  const [cursor, setCursor] = createSignal("0")
  const [paused, setPaused] = createSignal(false)
  const [notice, setNotice] = createSignal("")
  let timer: number | undefined
  let previewSeeded = false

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
      window.setTimeout(() => append({
        id: uid("assistant"),
        type: "message",
        role: "assistant",
        content: "我已进入预览模式。你可以先验证会话、输入、操作卡片和轮询界面；接入后端后这里会变成真实 Agent 事件流。",
        created_at: nowIso(),
        status: "preview",
      }), 350)
    }
  }

  async function refreshStatus() {
    try {
      const data = await apiFetch<BridgeStatus>(config(), AGENT_API.status)
      setStatus(data)
      if (mode() === "offline") setMode("checking")
    } catch {
      setStatus(null)
      if (mode() !== "preview" && mode() !== "paused") setMode("offline")
    }
  }

  async function pollOnce() {
    if (paused()) return
    try {
      const data = await apiFetch<{ cursor?: string | number; events?: unknown[] }>(
        config(),
        `${AGENT_API.events}?after=${encodeURIComponent(cursor())}&limit=100`,
      )
      if (mode() !== "live") setMode("live")
      setNotice("")
      if (data.cursor !== undefined) setCursor(String(data.cursor))
      const converted = (data.events || []).map(toChatItem).filter((item): item is ChatItem => Boolean(item))
      if (converted.length) setItems((list) => [...list, ...converted])
    } catch (error) {
      if (isMissingEndpoint(error)) {
        enterPreview()
      } else {
        setMode("offline")
        setNotice("无法连接 Bridge。请确认 geminilink 正在运行，并检查 URL/token。")
      }
    }
  }

  function stopPolling() {
    if (timer !== undefined) window.clearInterval(timer)
    timer = undefined
  }

  function startPolling() {
    stopPolling()
    void refreshStatus()
    void pollOnce()
    timer = window.setInterval(() => {
      void refreshStatus()
      void pollOnce()
    }, 2000)
  }

  function reconnect() {
    previewSeeded = false
    setCursor("0")
    setMode("checking")
    setNotice("")
    startPolling()
  }

  function saveConfig(next: BridgeConfig) {
    const normalized = { baseUrl: normalizeBaseUrl(next.baseUrl), token: next.token.trim() }
    localStorage.setItem(STORAGE_KEY, JSON.stringify(normalized))
    setConfig(normalized)
  }

  async function sendMessage(content: string) {
    const id = uid("user")
    append({ id, type: "message", role: "user", content, created_at: nowIso(), status: mode() === "preview" ? "preview" : "sending" })

    if (mode() === "preview") {
      window.setTimeout(() => append({
        id: uid("operation"),
        type: "operation",
        role: "assistant",
        content: "预览操作",
        created_at: nowIso(),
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

  startPolling()
  onCleanup(() => stopPolling())

  return (
    <div class="dark h-screen overflow-hidden bg-[#080c12] font-sans text-slate-200 antialiased">
      <div class="flex h-full">
        <Sidebar mode={mode()} status={status()} cursor={cursor()} polling={!paused()} />
        <main class="flex min-w-0 flex-1 flex-col bg-[radial-gradient(circle_at_top_left,rgba(87,100,242,0.12),transparent_28%),#0a0f16]">
          <header class="flex h-14 shrink-0 items-center justify-between border-b border-white/5 bg-[#0a0f16]/80 px-5 backdrop-blur">
            <div class="min-w-0">
              <div class="flex items-center gap-3">
                <h1 class="truncate text-sm font-bold text-slate-100">Gemini Task Mode Bridge</h1>
                <StatusPill mode={mode()} />
              </div>
              <div class="mt-0.5 truncate font-mono text-[10px] text-slate-500">{config().baseUrl}</div>
            </div>
            <div class="flex items-center gap-2">
              <Button variant="ghost" size="sm" class="text-xs text-slate-400 hover:bg-white/10 hover:text-slate-100" onClick={togglePaused}>{paused() ? "恢复轮询" : "暂停轮询"}</Button>
              <Button variant="ghost" size="sm" class="text-xs text-slate-400 hover:bg-white/10 hover:text-slate-100" onClick={reconnect}>重新连接</Button>
              <SettingsDialog config={config()} onSave={saveConfig} onReconnect={reconnect} />
            </div>
          </header>
          <ChatTimeline items={items()} notice={notice()} />
          <Composer disabled={mode() === "offline" || mode() === "checking"} onSend={sendMessage} />
        </main>
        <Inspector status={status()} />
      </div>
    </div>
  )
}

export default App
