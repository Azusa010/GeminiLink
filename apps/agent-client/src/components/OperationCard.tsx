import { Show } from "solid-js"
import type { OperationEvent } from "@ui/lib/types"

function statusColor(status: string | undefined) {
  const s = (status || "").toLowerCase()
  if (["ok", "completed", "success"].includes(s)) return "bg-[var(--good)] text-white"
  if (["running", "submitted"].includes(s)) return "bg-[var(--accent)] text-[#111827]"
  if (["conflict", "timed_out", "cancelled"].includes(s)) return "bg-[var(--warn)] text-[#111827]"
  if (["failed", "error"].includes(s)) return "bg-[var(--bad)] text-white"
  return "bg-[var(--accent-2)] text-white"
}

export function OperationCard(props: { operation: OperationEvent }) {
  const op = () => props.operation
  return (
    <article class="ml-10 w-[min(100%-2.5rem,720px)] border-2 border-[var(--line)] bg-[var(--paper-strong)] text-[var(--ink)] shadow-[7px_8px_0_var(--shadow)]">
      <div class="flex items-start justify-between gap-4 border-b-2 border-[var(--line)] px-4 py-3.5">
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <span class={`px-2 py-1 font-mono text-[10px] font-black uppercase tracking-[0.12em] ${statusColor(op().status)}`}>{op().status || "ok"}</span>
            <span class="font-mono text-[10px] font-bold uppercase tracking-[0.12em] text-[var(--muted)]">{op().action}</span>
          </div>
          <div class="editorial-display mt-2 truncate text-[26px] font-extrabold leading-8">{op().summary || `${op().action} ${op().status}`}</div>
          <div class="mt-1 truncate font-mono text-[11px] text-[var(--muted)]">{op().target}</div>
        </div>
        <div class="relative hidden h-24 w-24 shrink-0 overflow-hidden border-2 border-[var(--line)] sm:block">
          <div class="halftone-pink absolute inset-0" />
          <div class="halftone-cyan absolute inset-x-4 inset-y-5 border border-[var(--line)] bg-[var(--paper)]/20" />
        </div>
      </div>
      <div class="px-4 py-3 text-xs font-semibold leading-6 text-[var(--muted)]">
        <div>
          {op().detail || "Agent operation event"}
          <Show when={op().duration_ms !== undefined}> · 耗时 {op().duration_ms} ms</Show>
          <Show when={op().bytes !== undefined}> · {op().bytes} bytes</Show>
        </div>
        <Show when={op().output}>
          <pre class="mt-2 max-h-52 overflow-auto border-2 border-[var(--line)] bg-[var(--paper-soft)] p-3 font-mono text-[11px] leading-5 text-[var(--ink)]">{op().output}</pre>
        </Show>
      </div>
    </article>
  )
}
