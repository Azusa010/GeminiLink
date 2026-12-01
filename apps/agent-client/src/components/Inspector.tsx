import { For, Show } from "solid-js"
import type { AuditInfo, BridgeMode, BridgeStatus } from "@ui/lib/types"
import { Badge } from "@ui/components/ui/badge"

export function Inspector(props: { status: BridgeStatus | null; mode: BridgeMode }) {
  const audits = () => (props.status?.recent_audit ?? []).slice(0, 6)
  const healthWidth = () => ({ live: "78%", preview: "52%", checking: "36%", paused: "30%", offline: "14%" })[props.mode]
  const healthText = () => ({ live: "Polling healthy", preview: "Preview mode", checking: "Checking bridge", paused: "Polling paused", offline: "Bridge offline" })[props.mode]
  const healthClass = () => props.mode === "live" ? "text-emerald-300" : props.mode === "offline" ? "text-red-300" : "text-yellow-200"
  return (
    <aside class="hidden h-full w-[256px] shrink-0 border-l border-white/5 bg-[#0c1119] xl:block">
      <div class="p-5">
        <div class="text-[10px] font-bold tracking-[0.14em] text-slate-500">BRIDGE CONTEXT</div>
        <div class="mt-3 rounded-2xl border border-white/5 bg-[#101722] p-4">
          <div class="text-xs font-semibold text-slate-200">连接健康度</div>
          <div class="mt-1.5 text-[10px] text-slate-500">{props.status ? "Bridge status connected" : "等待 Bridge 状态"}</div>
          <div class="mt-3 h-1.5 rounded-full bg-slate-800">
            <div class="h-full rounded-full bg-emerald-400 transition-all" style={{ width: healthWidth() }} />
          </div>
          <div class={`mt-2 text-[10px] font-medium ${healthClass()}`}>{healthText()}</div>
        </div>

        <div class="mt-6 text-[10px] font-bold tracking-[0.14em] text-slate-500">OPERATIONS</div>
        <div class="mt-3 rounded-2xl border border-white/5 bg-[#101722] p-2">
          <Show when={audits().length > 0} fallback={<div class="p-3 text-[11px] text-slate-500">暂无操作。文件读写、patch、search 和 exec 会显示在这里。</div>}>
            <For each={audits()}>
              {(audit: AuditInfo) => (
                <div class="border-b border-white/5 px-2 py-2.5 last:border-0">
                  <div class="flex items-center gap-2">
                    <span class={`size-1.5 rounded-full ${audit.status === "ok" ? "bg-emerald-300" : "bg-yellow-300"}`} />
                    <span class="min-w-0 flex-1 truncate text-[11px] font-medium text-slate-300">{audit.action} · {audit.target}</span>
                  </div>
                  <div class="mt-1 pl-3.5 text-[10px] text-slate-500">{audit.status} · {audit.duration_ms ?? 0}ms</div>
                </div>
              )}
            </For>
          </Show>
        </div>

        <div class="mt-6 text-[10px] font-bold tracking-[0.14em] text-slate-500">SECURITY</div>
        <div class="mt-3 rounded-2xl border border-white/5 bg-[#101722] p-4">
          <div class="text-xs font-semibold text-slate-200">Token 不明文展示</div>
          <div class="mt-1 text-[10px] leading-4 text-slate-500">仅保存在本地客户端配置中</div>
          <div class="mt-3 flex gap-2">
            <Badge variant="outline" class="border-emerald-400/20 bg-emerald-400/10 text-emerald-200">path guard</Badge>
            <Badge variant="outline" class="border-indigo-400/20 bg-indigo-400/10 text-indigo-200">read-only</Badge>
          </div>
        </div>
      </div>
    </aside>
  )
}
