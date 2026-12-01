export type BridgeMode = "checking" | "live" | "preview" | "offline" | "paused"

export type OperationStatus = "ok" | "submitted" | "running" | "completed" | "conflict" | "failed" | "cancelled" | "timed_out"

export interface OperationEvent {
  action: string
  target: string
  status: OperationStatus | string
  summary?: string
  detail?: string
  duration_ms?: number
  bytes?: number
  output?: string
}

export interface ChatItem {
  id: string
  type: "message" | "operation"
  role: "user" | "assistant"
  content: string
  created_at: string
  status?: string
  operation?: OperationEvent
}

export interface RootInfo {
  alias: string
  path: string
  read_only?: boolean
}

export interface TokenInfo {
  id?: string
  name?: string
  /** Present on the localhost-only `/_ui/status` payload. Not returned by `/roots`. */
  secret?: string
  roots?: RootInfo[]
  allow_exec?: boolean
}

export interface AuditInfo {
  ts?: string
  action?: string
  target?: string
  status?: string
  duration_ms?: number
  bytes?: number
}

export interface BridgeStatus {
  device_name?: string
  bind_addr?: string
  tunnel?: {
    mode?: string
    status?: string
    public_url?: string | null
  }
  tokens?: TokenInfo[]
  recent_audit?: AuditInfo[]
}

export interface BridgeConfig {
  baseUrl: string
  token: string
}
