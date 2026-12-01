import { Show } from "solid-js"
import type { OperationEvent } from "@ui/lib/types"
import { Badge } from "@ui/components/ui/badge"
import { Card, CardContent } from "@ui/components/ui/card"

function tone(status: string | undefined) {
  const s = (status || "").toLowerCase()
  if (["ok", "completed", "success", "running"].includes(s)) return "border-emerald-400/25 bg-emerald-400/10 text-emerald-200"
  if (["conflict", "submitted", "timed_out", "cancelled"].includes(s)) return "border-yellow-400/25 bg-yellow-400/10 text-yellow-200"
  if (["failed", "error"].includes(s)) return "border-red-400/25 bg-red-400/10 text-red-200"
  return "border-indigo-400/25 bg-indigo-400/10 text-indigo-200"
}

export function OperationCard(props: { operation: OperationEvent }) {
  const op = () => props.operation
  return (
    <Card class="ml-11 w-[min(100%-2.75rem,720px)] overflow-hidden rounded-2xl border-white/5 bg-[#101824]/95 py-0 shadow-xl shadow-black/20 ring-white/10">
      <div class="flex items-center justify-between gap-3 border-b border-white/5 bg-white/[0.025] px-4 py-3">
        <div class="flex min-w-0 items-center gap-3">
          <div class="grid size-8 shrink-0 place-items-center rounded-lg bg-indigo-400/15 font-mono text-[11px] font-bold text-indigo-200">
            {(op().action || "OP").slice(0, 2).toUpperCase()}
          </div>
          <div class="min-w-0">
            <div class="truncate text-[13px] font-semibold text-slate-100">{op().summary || `${op().action} ${op().status}`}</div>
            <div class="truncate font-mono text-[11px] text-slate-500">{op().target}</div>
          </div>
        </div>
        <Badge variant="outline" class={`h-6 rounded-full px-2.5 ${tone(op().status)}`}>{op().status || "ok"}</Badge>
      </div>
      <CardContent class="px-4 py-3 text-xs leading-6 text-slate-400">
        <div>
          {op().detail || "Agent operation event"}
          <Show when={op().duration_ms !== undefined}> · 耗时 {op().duration_ms} ms</Show>
          <Show when={op().bytes !== undefined}> · {op().bytes} bytes</Show>
        </div>
        <Show when={op().output}>
          <pre class="mt-2 overflow-auto rounded-lg border border-white/5 bg-black/30 p-3 font-mono text-[11px] leading-5 text-slate-300">{op().output}</pre>
        </Show>
      </CardContent>
    </Card>
  )
}
