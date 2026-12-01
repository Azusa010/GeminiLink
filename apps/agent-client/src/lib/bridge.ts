import { invoke } from "@tauri-apps/api/core"
import type { BridgeConfig } from "./types"

export const AGENT_API = {
  send: "/api/agent/messages",
  events: "/api/agent/events",
  status: "/_ui/status",
}

export function defaultBaseUrl() {
  if (import.meta.env.DEV && location.port === "1420") return location.origin
  return "http://127.0.0.1:18790"
}

export function normalizeBaseUrl(value: string) {
  let normalized = String(value || "").trim().replace(/\/+$/, "")
  if (!normalized) return ""
  if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(normalized)) normalized = `http://${normalized}`
  try {
    return new URL(normalized).origin
  } catch {
    return normalized
  }
}

export class BridgeHttpError extends Error {
  status?: number

  constructor(message: string, status?: number) {
    super(message)
    this.status = status
  }
}

function parseResponse(text: string): unknown {
  try {
    return text ? JSON.parse(text) : {}
  } catch {
    return { raw: text }
  }
}

function responseError(data: unknown, status: number): BridgeHttpError {
  const message = typeof data === "object" && data && "error" in data ? String((data as { error: unknown }).error) : `HTTP ${status}`
  return new BridgeHttpError(message, status)
}

function inTauri() {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window
}

export async function configureNativeBridge(config: BridgeConfig) {
  if (!inTauri()) return
  await invoke("configure_bridge", { baseUrl: normalizeBaseUrl(config.baseUrl) })
}

export async function apiFetch<T>(config: BridgeConfig, path: string, options: RequestInit = {}): Promise<T> {
  const base = normalizeBaseUrl(config.baseUrl)
  const method = options.method || "GET"

  if (inTauri()) {
    const response = await invoke<{ status: number; body: string }>("bridge_request", {
      baseUrl: base,
      path,
      method,
      token: config.token || null,
      body: options.body ? String(options.body) : null,
    })
    const data = parseResponse(response.body)
    if (response.status < 200 || response.status >= 300) throw responseError(data, response.status)
    return data as T
  }

  const headers = new Headers(options.headers)
  headers.set("Accept", "application/json")
  if (options.body && !headers.has("Content-Type")) headers.set("Content-Type", "application/json")
  if (config.token) headers.set("Authorization", `Bearer ${config.token}`)

  const response = await fetch(`${base}${path}`, { ...options, headers })
  const data = parseResponse(await response.text())
  if (!response.ok) throw responseError(data, response.status)
  return data as T
}

export function isMissingEndpoint(error: unknown) {
  return error instanceof BridgeHttpError && (error.status === 404 || error.status === 405 || error.status === 501)
}

export function createRecentEventCache(limit = 500) {
  const keys = new Set<string>()
  const order: string[] = []
  return {
    add(key: string) {
      if (keys.has(key)) return false
      keys.add(key)
      order.push(key)
      while (order.length > limit) {
        const oldest = order.shift()
        if (oldest) keys.delete(oldest)
      }
      return true
    },
    clear() {
      keys.clear()
      order.length = 0
    },
    size() {
      return keys.size
    },
  }
}

export function uid(prefix: string) {
  if (crypto.randomUUID) return `${prefix}_${crypto.randomUUID()}`
  return `${prefix}_${Date.now()}_${Math.random().toString(16).slice(2)}`
}

export function nowIso() {
  return new Date().toISOString()
}
