import { For, Show } from "solid-js"
import type { AuditInfo, BridgeMode, BridgeStatus } from "@ui/lib/types"

export function Inspector(props: { status: BridgeStatus | null; mode: BridgeMode }) {
  const audits = () => (props.status?.recent_audit ?? []).slice(0, 3)
  const healthWidth = () => ({ live: "86%", preview: "58%", checking: "38%", paused: "30%", offline: "14%" })[props.mode]
  const healthText = () => ({ live: "polling healthy", preview: "preview mode", checking: "checking bridge", paused: "polling paused", offline: "bridge offline" })[props.mode]

  return (
    <section class="relative z-10 grid shrink-0 grid-cols-[0.85fr_1.15fr] gap-3">
      <div class="border-2 border-[var(--line)] bg-[var(--paper)] p-3.5 text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">BRIDGE SIGNAL</div>
        <div class="mt-2 text-sm font-black">{healthText()}</div>
        <div class="mt-3 h-2 border border-[var(--line)] bg-[var(--paper-soft)]">
          <div class="h-full bg-[var(--accent)] transition-all" style={{ width: healthWidth() }} />
        </div>
        <div class="mt-2 text-[10px] font-semibold text-[var(--muted)]">{props.status ? "status connected" : "waiting for bridge"}</div>
      </div>

      <div class="min-w-0 border-2 border-[var(--line)] bg-[var(--paper)] p-3.5 text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">RECENT OPERATIONS</div>
        <Show when={audits().length > 0} fallback={<div class="mt-2 text-[11px] font-semibold text-[var(--muted)]">操作痕迹会出现在这里。</div>}>
          <div class="mt-2 space-y-1.5">
            <For each={audits()}>
              {(audit: AuditInfo) => (
                <div class="flex min-w-0 items-center gap-2 text-[10px] font-bold">
                  <span class={`size-1.5 shrink-0 rounded-full ${audit.status === "ok" ? "bg-[var(--good)]" : "bg-[var(--warn)]"}`} />
                  <span class="min-w-0 flex-1 truncate">{audit.action} · {audit.target}</span>
                  <span class="shrink-0 font-mono text-[var(--muted)]">{audit.duration_ms ?? 0}ms</span>
                </div>
              )}
            </For>
          </div>
        </Show>
      </div>
    </section>
  )
}
