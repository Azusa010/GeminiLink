import { readFileSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { describe, expect, it } from "vitest"
import appSource from "../App.tsx?raw"
import composerSource from "../components/Composer.tsx?raw"
import settingsSource from "../components/SettingsDialog.tsx?raw"
import sidebarSource from "../components/Sidebar.tsx?raw"
import entrySource from "../index.tsx?raw"
import htmlSource from "../../index.html?raw"
import tauriSource from "../../src-tauri/tauri.conf.json?raw"
import { consoleDescription, consoleLabel } from "./consoleCopy"
import { syncDocumentTheme } from "./theme"

const cssSource = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "../App.css"), "utf8")

function channel(value: number) {
  const normalized = value / 255
  return normalized <= 0.04045 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4
}

function luminance(hex: string) {
  const raw = hex.slice(1)
  const red = channel(Number.parseInt(raw.slice(0, 2), 16))
  const green = channel(Number.parseInt(raw.slice(2, 4), 16))
  const blue = channel(Number.parseInt(raw.slice(4, 6), 16))
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue
}

function contrast(foreground: string, background: string) {
  const lighter = Math.max(luminance(foreground), luminance(background))
  const darker = Math.min(luminance(foreground), luminance(background))
  return (lighter + 0.05) / (darker + 0.05)
}

describe("official window layout", () => {
  const app = appSource
  const sidebar = sidebarSource
  const tauri = JSON.parse(tauriSource) as {
    app: { windows: Array<{ width: number; height: number; minWidth: number; minHeight: number }> }
  }
  const window = tauri.app.windows[0]

  it("keeps the operations column visible across the official width range", () => {
    expect(window.minWidth).toBeLessThan(1024)
    expect(window.width).toBeGreaterThanOrEqual(window.minWidth)
    expect(app).toContain(`min-[${window.minWidth}px]:flex`)
    expect(app).toContain(`min-[${window.minWidth}px]:grid-cols-`)
    expect(app).toContain("data-operations-column")
    expect(app).not.toMatch(/lg:flex|lg:grid-cols|lg:hidden/)
    expect(app).toContain(`min-[${window.minWidth}px]:hidden`)
    expect(app).toContain("data-operations-drawer")
  })

  it("lets the sidebar scroll inside short official windows", () => {
    expect(window.minHeight).toBe(680)
    expect(window.height).toBe(820)
    const scroll = sidebar.match(/data-sidebar-scroll class="([^"]+)"/)?.[1] ?? ""
    expect(scroll).toContain("overflow-y-auto")
    expect(scroll).not.toContain("overflow-hidden")
    expect(sidebar).toContain('data-sidebar class="relative flex min-h-0 flex-1 flex-col"')
  })
})

describe("editorial theme sync", () => {
  const html = htmlSource
  const css = cssSource
  const entry = entrySource

  it("does not hardcode html.dark and follows prefers-color-scheme", () => {
    const htmlTag = html.match(/<html[^>]*>/)?.[0] ?? ""
    expect(htmlTag).not.toMatch(/\bdark\b/)
    expect(html).toContain('matchMedia("(prefers-color-scheme: dark)")')
    expect(html).toContain('media="(prefers-color-scheme: light)"')
    expect(html).toContain('media="(prefers-color-scheme: dark)"')
    expect(entry).toContain("watchDocumentTheme")
    expect(css).toContain("@media (prefers-color-scheme: dark)")
    expect(css).toContain("--popover: var(--paper)")
    expect(css).toContain("--foreground: var(--ink)")
    expect(css).toContain("--muted-foreground: var(--muted)")
  })

  it("toggles the component-library dark class with the active scheme", () => {
    document.documentElement.classList.remove("dark")
    syncDocumentTheme(false)
    expect(document.documentElement.classList.contains("dark")).toBe(false)
    syncDocumentTheme(true)
    expect(document.documentElement.classList.contains("dark")).toBe(true)
    syncDocumentTheme(false)
    expect(document.documentElement.classList.contains("dark")).toBe(false)
  })

  it("keeps white brand text on stops that clear WCAG AA", () => {
    const block = css.match(/\.brand-gradient\s*\{[^}]+\}/)?.[0] ?? ""
    const gradient = block.match(/linear-gradient\([^)]*\)/)?.[0] ?? ""
    const stops = gradient.match(/#[0-9a-fA-F]{6}/g) ?? []
    expect(stops.length).toBeGreaterThanOrEqual(3)
    expect(gradient).not.toMatch(/#38bdf8|#67e8f9|var\(--accent-3\)|IBM Plex Mono/)
    for (const stop of stops) expect(contrast("#ffffff", stop)).toBeGreaterThanOrEqual(4.5)
    expect(css).not.toContain("IBM Plex Mono")
  })
})

describe("operations copy", () => {
  it("follows bridge mode instead of a hardcoded live label", () => {
    const labels = (["live", "preview", "offline", "paused", "checking"] as const).map(consoleLabel)
    expect(new Set(labels).size).toBe(labels.length)
    expect(consoleLabel("live")).toBe("Live Agent")
    expect(consoleLabel("offline")).not.toContain("Live")
    expect(consoleDescription("paused")).toContain("暂停")
    expect(appSource).not.toContain(">Live Agent<")
    expect(composerSource).toContain("Shift+Enter")
    expect(settingsSource).toContain("Bridge 连接")
    expect(settingsSource).not.toContain("Bridge connection")
  })
})
