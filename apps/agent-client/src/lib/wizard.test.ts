import { describe, expect, it } from "vitest"
import { BridgeHttpError } from "./bridge"
import type { BridgeStatus } from "./types"
import {
  buildConnectionPrompt,
  connectionUrl,
  maskSecret,
  parseWizardPrefs,
  previewConnectionPrompt,
  probeFailureMessage,
  rootConfigSnippet,
  rootsFromStatus,
  serializeWizardPrefs,
  shouldAutoOpenWizard,
  tokenAfterProbe,
  tunnelLaunchCommand,
} from "./wizard"

const status: BridgeStatus = {
  device_name: "My-Windows-PC",
  bind_addr: "127.0.0.1:18790",
  tunnel: { mode: "ssh", status: "running", public_url: "https://example.lhr.life/" },
  tokens: [
    {
      id: "gemini-main",
      name: "Gemini Task",
      secret: "local-dashboard-secret",
      allow_exec: false,
      roots: [
        { alias: "workspace", path: "C:\\Projects\\my-app-gemini", read_only: false },
        { alias: "notes", path: "D:\\Notes", read_only: true },
      ],
    },
  ],
}

describe("wizard prefs", () => {
  it("opens automatically only before a token is saved", () => {
    expect(shouldAutoOpenWizard({ seen: false, tunnelMode: "quick" }, "")).toBe(true)
    expect(shouldAutoOpenWizard({ seen: false, tunnelMode: "quick" }, "  ")).toBe(true)
    expect(shouldAutoOpenWizard({ seen: false, tunnelMode: "quick" }, "already-set")).toBe(false)
    expect(shouldAutoOpenWizard({ seen: true, tunnelMode: "ssh" }, "")).toBe(false)
  })

  it("ignores invalid stored prefs", () => {
    expect(parseWizardPrefs(null)).toEqual({ seen: false, tunnelMode: "quick" })
    expect(parseWizardPrefs("{")).toEqual({ seen: false, tunnelMode: "quick" })
    expect(parseWizardPrefs(JSON.stringify({ seen: true, tunnelMode: "none" }))).toEqual({
      seen: true,
      tunnelMode: "quick",
    })
    expect(serializeWizardPrefs({ seen: true, tunnelMode: "named" })).toBe(
      JSON.stringify({ seen: true, tunnelMode: "named" }),
    )
  })
})

describe("connection prompt", () => {
  it("matches the local console block and prefers the public tunnel", () => {
    const target = connectionUrl(status, "http://localhost:1420")
    expect(target).toEqual({ url: "https://example.lhr.life", source: "tunnel" })
    expect(buildConnectionPrompt({
      url: target.url,
      token: "local-dashboard-secret",
      deviceName: "My-Windows-PC",
    })).toBe(`使用 geminilink 技能连接我的本地 Windows 电脑：
- GEMINILINK_URL: https://example.lhr.life
- GEMINILINK_TOKEN: local-dashboard-secret
- 设备名: My-Windows-PC`)
  })

  it("falls back to the bind address, then the client address", () => {
    expect(connectionUrl({ ...status, tunnel: { mode: "quick", status: "starting", public_url: null } }, "http://localhost:1420"))
      .toEqual({ url: "http://127.0.0.1:18790", source: "bind" })
    expect(connectionUrl(null, "https://bridge.example.com/ignored"))
      .toEqual({ url: "https://bridge.example.com", source: "configured" })
  })

  it("masks the token in the preview", () => {
    const preview = previewConnectionPrompt({
      url: "https://example.lhr.life",
      token: "local-dashboard-secret",
      deviceName: "My-Windows-PC",
    })
    expect(preview).toContain("lo••••et")
    expect(preview).not.toContain("local-dashboard-secret")
    expect(maskSecret("abcd")).toBe("••••")
    expect(previewConnectionPrompt({ url: "http://127.0.0.1:18790", token: "  ", deviceName: "本地设备" }))
      .toContain("(未填写)")
  })
})

describe("detected bridge details", () => {
  it("lists roots without inventing any", () => {
    expect(rootsFromStatus(status)).toEqual([
      { alias: "workspace", path: "C:\\Projects\\my-app-gemini", readOnly: false, tokenName: "Gemini Task" },
      { alias: "notes", path: "D:\\Notes", readOnly: true, tokenName: "Gemini Task" },
    ])
    expect(rootsFromStatus(null)).toEqual([])
  })

  it("fills an empty token and leaves a typed token alone", () => {
    expect(tokenAfterProbe("", status)).toMatchObject({ token: "local-dashboard-secret", filled: true })
    expect(tokenAfterProbe("  typed-by-hand  ", status)).toMatchObject({
      token: "  typed-by-hand  ",
      filled: false,
    })
    expect(tokenAfterProbe("", { tokens: [{ name: "empty" }] }).token).toBe("")
  })

  it("copies a root object in geminilink.json shape", () => {
    expect(JSON.parse(rootConfigSnippet({ alias: " workspace ", path: " C:\\Work ", readOnly: true }))).toEqual({
      alias: "workspace",
      path: "C:\\Work",
      read_only: true,
    })
  })

  it("points each tunnel choice at the existing launcher", () => {
    expect(tunnelLaunchCommand("quick")).toBe(".\\scripts\\start-geminilink.ps1")
    expect(tunnelLaunchCommand("ssh")).toContain("-UseSshTunnel")
    expect(tunnelLaunchCommand("named")).toContain("--tunnel-mode named")
  })
})

describe("probeFailureMessage", () => {
  it("explains the localhost-only status endpoint", () => {
    expect(probeFailureMessage(new BridgeHttpError("forbidden", 403))).toContain("127.0.0.1:18790")
    expect(probeFailureMessage(new Error("Failed to fetch"))).toContain("Failed to fetch")
  })
})
