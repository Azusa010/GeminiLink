import type { BridgeMode } from "./types"

const labels: Record<BridgeMode, string> = {
  live: "Live Agent",
  preview: "Preview Agent",
  offline: "Bridge Offline",
  paused: "Polling Paused",
  checking: "Checking Bridge",
}

const descriptions: Record<BridgeMode, string> = {
  live: "Gemini 正在通过 polling bridge 处理 workspace 里的变更。",
  preview: "Agent API 尚未接入，当前展示本地预览事件。",
  offline: "Bridge 当前不可达；恢复后事件流会自动继续同步。",
  paused: "轮询已暂停，恢复后继续接收 Agent 事件。",
  checking: "正在检查 Bridge 连接和 agent 事件流。",
}

export function consoleLabel(mode: BridgeMode) {
  return labels[mode]
}

export function consoleDescription(mode: BridgeMode) {
  return descriptions[mode]
}
