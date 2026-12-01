import type { BridgeStatus } from "./types"

export function deviceLabel(status: BridgeStatus | null) {
  return status?.device_name || "本地设备"
}

export function tunnelLabel(status: BridgeStatus | null) {
  const tunnel = status?.tunnel
  if (!tunnel?.mode && !tunnel?.status) return "未连接"
  return [tunnel?.mode, tunnel?.status].filter(Boolean).join("/")
}

export function cursorLabel(cursor: string, polling: boolean) {
  return polling ? cursor || "0" : "paused"
}
