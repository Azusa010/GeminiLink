import { For, Show } from "solid-js"
import type { AuditInfo, BridgeMode, BridgeStatus, RootInfo } from "@ui/lib/types"

function rootsOf(status: BridgeStatus | null): RootInfo[] {
  return (status?.tokens ?? []).flatMap((token) => token.roots ?? [])
}

export function Inspector(props: { status: BridgeStatus | null; mode: BridgeMode; class?: string }) {
  const audits = () => (props.status?.recent_audit ?? []).slice(0, 6)
  const roots = () => rootsOf(props.status)
  const healthWidth = () => ({ live: "86%", preview: "58%", checking: "38%", paused: "30%", offline: "14%" })[props.mode]
  const healthText = () => ({ live: "polling healthy", preview: "preview mode", checking: "checking bridge", paused: "polling paused", offline: "bridge offline" })[props.mode]
  const healthColor = () => ({ live: "var(--good)", preview: "var(--warn)", checking: "var(--accent-3)", paused: "var(--faint)", offline: "var(--bad)" })[props.mode]

  return (
    <section class={`relative z-10 shrink-0 overflow-y-auto border-2 border-[var(--line)] bg-[var(--paper)] p-3.5 text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)] ${props.class ?? "max-h-[34vh]"}`}>
      <div class="grid grid-cols-2 gap-3">
        <div>
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">BRIDGE SIGNAL</div>
          <div class="mt-1.5 text-sm font-black">{healthText()}</div>
          <div class="mt-2 h-2 border border-[var(--line)] bg-[var(--paper-soft)]">
            <div class="h-full transition-all" style={{ width: healthWidth(), background: healthColor() }} />
          </div>
        </div>
        <div class="min-w-0 text-[10px] font-semibold text-[var(--muted)]">
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">CONNECTION</div>
          <div class="mt-1.5 truncate">设备：{props.status?.device_name || "本地设备"}</div>
          <div class="truncate">隧道：{props.status?.tunnel ? `${props.status.tunnel.mode}/${props.status.tunnel.status}` : "未连接"}</div>
          <div class="truncate">Token 不明文展示 · path guard</div>
        </div>
      </div>

      <div class="mt-3 grid grid-cols-2 gap-3 border-t border-[var(--soft-line)] pt-3">
        <div class="min-w-0">
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">RECENT OPERATIONS</div>
          <Show when={audits().length > 0} fallback={<div class="mt-1.5 text-[10px] font-semibold text-[var(--muted)]">暂无操作。</div>}>
            <div class="mt-1.5 space-y-1">
              <For each={audits()}>
                {(audit: AuditInfo) => (
                  <div class="text-[10px] font-bold">
                    <div class="flex min-w-0 items-center gap-1.5">
                      <span class={`size-1.5 shrink-0 rounded-full ${audit.status === "ok" ? "bg-[var(--good)]" : "bg-[var(--warn)]"}`} />
                      <span class="min-w-0 flex-1 truncate">{audit.action} · {audit.target}</span>
                    </div>
                    <div class="pl-3 text-[9px] font-semibold text-[var(--muted)]">{audit.status} · {audit.duration_ms ?? 0}ms</div>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>

        <div class="min-w-0">
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">WORKSPACE ROOTS</div>
          <Show when={roots().length > 0} fallback={<div class="mt-1.5 text-[10px] font-semibold text-[var(--muted)]">等待授权目录。</div>}>
            <div class="mt-1.5 space-y-1.5">
              <For each={roots()}>
                {(root) => (
                  <div class="border border-[var(--soft-line)] bg-[var(--paper-soft)] px-2 py-1.5">
                    <div class="flex items-center justify-between gap-2 text-[10px] font-black">
                      <span class="truncate">{root.alias}</span>
                      <span class="shrink-0 text-[9px] uppercase text-[var(--muted)]">{root.read_only ? "read only" : "writable"}</span>
                    </div>
                    <div class="mt-0.5 truncate font-mono text-[9px] text-[var(--muted)]" title={root.path}>{root.path}</div>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
      </div>
    </section>
  )
}
