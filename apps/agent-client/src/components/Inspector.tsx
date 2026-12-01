import { For, Show } from "solid-js"
import type { AuditInfo, BridgeMode, BridgeStatus, RootInfo } from "@ui/lib/types"
import { cursorLabel, deviceLabel, tunnelLabel } from "@ui/lib/statusText"

function rootsOf(status: BridgeStatus | null): RootInfo[] {
  return (status?.tokens ?? []).flatMap((token) => token.roots ?? [])
}

function auditDot(status: string | undefined) {
  const value = (status || "").toLowerCase()
  if (["ok", "completed", "success"].includes(value)) return "bg-[var(--good)]"
  if (["failed", "error", "timed_out"].includes(value)) return "bg-[var(--bad)]"
  return "bg-[var(--warn)]"
}

export function Inspector(props: { status: BridgeStatus | null; mode: BridgeMode; cursor?: string; polling?: boolean; class?: string }) {
  const audits = () => (props.status?.recent_audit ?? []).slice(0, 6)
  const roots = () => rootsOf(props.status)
  const healthWidth = () => ({ live: "86%", preview: "58%", checking: "38%", paused: "30%", offline: "14%" })[props.mode]
  const healthText = () => ({ live: "polling healthy", preview: "preview mode", checking: "checking bridge", paused: "polling paused", offline: "bridge offline" })[props.mode]
  const healthColor = () => ({ live: "var(--good)", preview: "var(--warn)", checking: "var(--accent-3)", paused: "var(--faint)", offline: "var(--bad)" })[props.mode]

  return (
    <section data-inspector class={`relative z-10 shrink-0 overflow-y-auto border-2 border-[var(--line)] bg-[var(--paper)] p-3.5 text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)] ${props.class ?? "max-h-[min(240px,34vh)]"}`}>
      <div class="grid grid-cols-2 gap-3">
        <div>
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">BRIDGE SIGNAL</div>
          <div data-field="health" class="mt-1.5 text-sm font-black">{healthText()}</div>
          <div class="mt-2 h-2 border border-[var(--line)] bg-[var(--paper-soft)]">
            <div data-field="health-bar" class="h-full transition-all" style={{ width: healthWidth(), background: healthColor() }} />
          </div>
        </div>
        <div class="min-w-0 text-[10px] font-semibold leading-4 text-[var(--muted)]">
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">CONNECTION</div>
          <div data-field="device" class="mt-1.5 break-words">设备：{deviceLabel(props.status)}</div>
          <div data-field="tunnel" class="break-words">隧道：{tunnelLabel(props.status)}</div>
          <Show when={props.cursor !== undefined}>
            <div data-field="cursor" class="break-all">轮询：{cursorLabel(props.cursor || "", props.polling !== false)}</div>
          </Show>
          <div>Token 不明文展示 · path guard</div>
        </div>
      </div>

      <div class="mt-3 grid grid-cols-2 gap-3 border-t border-[var(--soft-line)] pt-3">
        <div class="min-w-0">
          <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">RECENT OPERATIONS</div>
          <Show when={audits().length > 0} fallback={<div class="mt-1.5 text-[10px] font-semibold text-[var(--muted)]">暂无操作。</div>}>
            <div class="mt-1.5 space-y-1">
              <For each={audits()}>
                {(audit: AuditInfo) => (
                  <div data-field="audit" class="text-[10px] font-bold">
                    <div class="flex min-w-0 items-center gap-1.5">
                      <span class={`size-1.5 shrink-0 rounded-full ${auditDot(audit.status)}`} />
                      <span class="min-w-0 flex-1 break-words">{audit.action} · {audit.target}</span>
                    </div>
                    <div data-field="audit-status" class="pl-3 text-[9px] font-semibold text-[var(--muted)]">{audit.status} · {audit.duration_ms ?? 0}ms</div>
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
                      <span class="break-words">{root.alias}</span>
                      <span class="shrink-0 text-[9px] uppercase text-[var(--muted)]">{root.read_only ? "read only" : "writable"}</span>
                    </div>
                    <div data-field="root-path" class="mt-0.5 break-all font-mono text-[9px] leading-4 text-[var(--muted)]">{root.path}</div>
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
