import { BridgeHttpError, normalizeBaseUrl } from "./bridge"
import type { BridgeStatus, RootInfo } from "./types"

/** Local wizard memory. The bridge URL and token stay in the existing client config. */
export const WIZARD_STORAGE_KEY = "geminilink.agent-client.wizard"

export const TUNNEL_CHOICES = ["quick", "named", "ssh"] as const
export type TunnelChoice = (typeof TUNNEL_CHOICES)[number]

export interface WizardPrefs {
  seen: boolean
  tunnelMode: TunnelChoice
}

export interface ConnectionTarget {
  url: string
  source: "tunnel" | "bind" | "configured"
}

export interface WizardRoot {
  alias: string
  path: string
  readOnly: boolean
  tokenName?: string
}

export function defaultWizardPrefs(): WizardPrefs {
  return { seen: false, tunnelMode: "quick" }
}

export function isTunnelChoice(value: unknown): value is TunnelChoice {
  return typeof value === "string" && (TUNNEL_CHOICES as readonly string[]).includes(value)
}

export function parseWizardPrefs(raw: string | null | undefined): WizardPrefs {
  const defaults = defaultWizardPrefs()
  if (!raw) return defaults
  try {
    const parsed = JSON.parse(raw) as Partial<WizardPrefs>
    return {
      seen: parsed.seen === true,
      tunnelMode: isTunnelChoice(parsed.tunnelMode) ? parsed.tunnelMode : defaults.tunnelMode,
    }
  } catch {
    return defaults
  }
}

export function serializeWizardPrefs(prefs: WizardPrefs): string {
  return JSON.stringify({
    seen: prefs.seen === true,
    tunnelMode: isTunnelChoice(prefs.tunnelMode) ? prefs.tunnelMode : "quick",
  })
}

/** Open on first launch only when the client has never stored a token. */
export function shouldAutoOpenWizard(prefs: WizardPrefs, token: string): boolean {
  return !prefs.seen && token.trim() === ""
}

export function rootsFromStatus(status: BridgeStatus | null | undefined): WizardRoot[] {
  return (status?.tokens ?? []).flatMap((token) =>
    (token.roots ?? []).map((root: RootInfo) => ({
      alias: root.alias,
      path: root.path,
      readOnly: root.read_only === true,
      tokenName: token.name,
    })),
  )
}

export function firstTokenSecret(status: BridgeStatus | null | undefined): string {
  for (const token of status?.tokens ?? []) {
    const secret = token.secret?.trim()
    if (secret) return secret
  }
  return ""
}

export function tokenAfterProbe(currentToken: string, status: BridgeStatus | null | undefined): {
  token: string
  filled: boolean
  note: string
} {
  const detected = firstTokenSecret(status)
  const current = currentToken.trim()
  if (!current && detected) {
    return {
      token: detected,
      filled: true,
      note: "已从本机控制台填入 token。只在输入框为空时写入，不会覆盖已填写的 token。",
    }
  }
  if (detected && current === detected) {
    return { token: currentToken, filled: false, note: "当前 token 与本机控制台一致。" }
  }
  if (detected) {
    return { token: currentToken, filled: false, note: "本机控制台有 token，但输入框已有内容，未覆盖。" }
  }
  return {
    token: currentToken,
    filled: false,
    note: "状态里没有 token。请从 geminilink.json 或启动日志手动填写。",
  }
}

/**
 * URL pasted to Gemini Task. Prefer the live tunnel, then the bridge bind address
 * (same fallback as the local `/_ui` console), then whatever the desktop client is using.
 */
export function connectionUrl(status: BridgeStatus | null | undefined, fallbackBaseUrl: string): ConnectionTarget {
  const publicUrl = status?.tunnel?.public_url?.trim().replace(/\/+$/, "")
  if (publicUrl) return { url: publicUrl, source: "tunnel" }
  const bind = status?.bind_addr?.trim()
  if (bind) return { url: `http://${bind}`, source: "bind" }
  return { url: normalizeBaseUrl(fallbackBaseUrl) || "http://127.0.0.1:18790", source: "configured" }
}

export function connectionDeviceName(status: BridgeStatus | null | undefined): string {
  return status?.device_name?.trim() || "本地设备"
}

/** Same block the local console copies for Gemini Task. */
export function buildConnectionPrompt(input: { url: string; token: string; deviceName: string }): string {
  return `使用 geminilink 技能连接我的本地 Windows 电脑：
- GEMINILINK_URL: ${input.url}
- GEMINILINK_TOKEN: ${input.token}
- 设备名: ${input.deviceName}`
}

export function maskSecret(value: string): string {
  const trimmed = value.trim()
  if (!trimmed) return ""
  if (trimmed.length <= 4) return "••••"
  return `${trimmed.slice(0, 2)}••••${trimmed.slice(-2)}`
}

export function previewConnectionPrompt(input: { url: string; token: string; deviceName: string }): string {
  const token = input.token.trim() ? maskSecret(input.token) : "(未填写)"
  return buildConnectionPrompt({ url: input.url, token, deviceName: input.deviceName })
}

export function rootConfigSnippet(input: { alias: string; path: string; readOnly: boolean }): string {
  return JSON.stringify(
    {
      alias: input.alias.trim() || "workspace",
      path: input.path.trim(),
      read_only: input.readOnly,
    },
    null,
    2,
  )
}

export function tunnelLaunchCommand(mode: TunnelChoice): string {
  switch (mode) {
    case "quick":
      return ".\\scripts\\start-geminilink.ps1"
    case "named":
      return ".\\geminilink.exe --tunnel-mode named"
    case "ssh":
      return ".\\scripts\\start-geminilink.ps1 -UseSshTunnel"
  }
}

export function tunnelLaunchNote(mode: TunnelChoice): string {
  switch (mode) {
    case "quick":
      return "沿用现有启动脚本，使用 Cloudflare Quick Tunnel。配置里 tunnel.mode 默认为 quick。"
    case "named":
      return "在 geminilink.json 填写 tunnel.mode 为 named、named_tunnel_token，以及可选的 public_url，然后用现有 CLI 启动。向导不会改这个文件。"
    case "ssh":
      return "沿用现有脚本的 -UseSshTunnel，等价于 geminilink --tunnel-mode ssh（localhost.run）。"
  }
}

export function probeFailureMessage(error: unknown): string {
  if (error instanceof BridgeHttpError) {
    if (error.status === 403) {
      return "这个地址拒绝了本地状态接口。/_ui/status 只允许本机访问；请改填 http://127.0.0.1:18790，不要填公网隧道地址。"
    }
    return `检测失败：${error.message}`
  }
  const message = error instanceof Error ? error.message : String(error)
  return `无法连接 Bridge：${message}。请确认 geminilink 已启动。地址和 token 仍可手动填写。`
}
