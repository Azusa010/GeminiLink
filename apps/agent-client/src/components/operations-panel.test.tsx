import { render } from "@solidjs/web"
import { afterEach, describe, expect, it } from "vitest"
import type { BridgeStatus } from "@ui/lib/types"
import { Inspector } from "./Inspector"
import { OperationsSummary, Sidebar } from "./Sidebar"
import { StatusPill, statusSurface } from "./StatusPill"

const longPath = "/Users/dev/GeminiLink/workspace/projects/authorized-root"
const status: BridgeStatus = {
  device_name: "studio-mac",
  tunnel: { mode: "cloudflare", status: "connected" },
  tokens: [{
    roots: [
      { alias: "repo", path: longPath, read_only: false },
      { alias: "notes", path: "/Users/dev/notes", read_only: true },
      { alias: "extra", path: "/tmp/extra-root", read_only: false },
      { alias: "fourth", path: "/var/fourth-root", read_only: true },
    ],
  }],
  recent_audit: Array.from({ length: 7 }, (_, index) => ({
    action: `action-${index}`,
    target: `/tmp/target-${index}`,
    status: index === 5 ? "failed" : "ok",
    duration_ms: 10 + index,
  })),
}

const mounts: Array<{ dispose: () => void }> = []

function mount(view: () => unknown) {
  const root = document.createElement("div")
  document.body.appendChild(root)
  const dispose = render(() => view() as never, root)
  const mounted = {
    root,
    dispose() {
      dispose()
      root.remove()
    },
  }
  mounts.push(mounted)
  return mounted
}

afterEach(() => {
  for (const mounted of mounts.splice(0)) mounted.dispose()
})

describe("operations panels", () => {
  it("shows device, tunnel, cursor, and every workspace path", () => {
    const view = mount(() => (
      <>
        <OperationsSummary mode="live" status={status} cursor="42" polling />
        <Sidebar mode="live" status={status} cursor="42" polling />
        <Inspector status={status} mode="live" cursor="42" polling />
      </>
    ))

    expect(view.root.textContent).toContain("studio-mac")
    expect(view.root.textContent).toContain("cloudflare/connected")
    expect(view.root.textContent).toContain("42")
    for (const root of status.tokens?.[0]?.roots ?? []) {
      expect(view.root.textContent).toContain(root.path)
    }
    expect(view.root.querySelector("[data-sidebar-scroll]")?.className).toContain("overflow-y-auto")
    expect(view.root.querySelectorAll("[data-field='audit']")).toHaveLength(6)
    expect(view.root.textContent).toContain("action-5")
    expect(view.root.textContent).toContain("failed · 15ms")
    expect(view.root.textContent).not.toContain("action-6")
  })

  it("keeps paused cursor and offline health distinguishable", () => {
    const view = mount(() => (
      <>
        <OperationsSummary mode="paused" status={null} cursor="9" polling={false} />
        <Inspector status={null} mode="offline" />
        <StatusPill mode="checking" />
        <StatusPill mode="preview" />
        <StatusPill mode="offline" />
      </>
    ))

    expect(view.root.querySelector("[data-field='cursor']")?.textContent).toBe("paused")
    expect(view.root.querySelector("[data-field='health']")?.textContent).toBe("bridge offline")
    const bar = view.root.querySelector("[data-field='health-bar']") as HTMLElement
    expect(bar.style.backgroundColor || bar.style.background).toContain("--bad")
    const pills = [...view.root.querySelectorAll("[data-field='status-pill']")] as HTMLElement[]
    expect(pills.map((pill) => pill.textContent?.trim())).toEqual(["检查中", "预览模式", "OFFLINE"])
    const surfaces = (["checking", "preview", "offline", "paused", "live"] as const).map(statusSurface)
    expect(new Set(surfaces).size).toBe(surfaces.length)
    expect(statusSurface("offline")).toContain("--bad")
    expect(statusSurface("checking")).not.toBe(statusSurface("preview"))
  })
})
