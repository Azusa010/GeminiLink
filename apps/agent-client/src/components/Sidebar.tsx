import { For, Show } from "solid-js"
import type { BridgeMode, BridgeStatus, RootInfo } from "@ui/lib/types"
import { StatusPill } from "./StatusPill"
import { Separator } from "@ui/components/ui/separator"

function rootsOf(status: BridgeStatus | null): RootInfo[] {
  return (status?.tokens ?? []).flatMap((token) => token.roots ?? [])
}

export function Sidebar(props: { mode: BridgeMode; status: BridgeStatus | null; cursor: string; polling: boolean }) {
  const roots = () => rootsOf(props.status)
  return (
    <aside class="flex h-full w-[232px] shrink-0 flex-col border-r border-white/5 bg-[#0c1119]">
      <div class="flex items-center gap-3 px-5 pb-5 pt-5">
        <div class="grid size-10 place-items-center rounded-2xl bg-gradient-to-br from-indigo-400 to-emerald-400 text-slate-950 shadow-lg shadow-indigo-950/30">
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M12 5v14M5 12h14" /></svg>
        </div>
        <div>
          <div class="text-[15px] font-bold text-slate-100">Agent Bridge</div>
          <div class="text-[11px] text-slate-500">桌面客户端</div>
        </div>
      </div>

      <div class="px-4">
        <div class="rounded-2xl border border-white/5 bg-[#111927] p-3.5">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-medium text-slate-200">连接状态</span>
            <StatusPill mode={props.mode} />
          </div>
          <div class="mt-3 space-y-1.5 text-[11px] text-slate-500">
            <div class="flex justify-between"><span>设备</span><span class="max-w-28 truncate text-slate-300">{props.status?.device_name || "本地设备"}</span></div>
            <div class="flex justify-between"><span>隧道</span><span class="max-w-28 truncate text-slate-300">{props.status?.tunnel ? `${props.status.tunnel.mode}/${props.status.tunnel.status}` : "未连接"}</span></div>
            <div class="flex justify-between"><span>轮询</span><span class="font-mono text-indigo-200">{props.polling ? `cursor ${props.cursor}` : "paused"}</span></div>
          </div>
        </div>
      </div>

      <div class="mt-6 px-5 text-[10px] font-bold tracking-[0.14em] text-slate-500">SESSIONS</div>
      <div class="mt-2 space-y-2 px-4">
        <div class="rounded-xl border border-indigo-300/20 bg-[#182233] px-3 py-2.5 shadow-sm">
          <div class="text-xs font-medium text-slate-100">当前 Agent 会话</div>
          <div class="mt-0.5 text-[10px] text-slate-500">polling-v1 · active</div>
        </div>
        <div class="rounded-xl border border-white/5 bg-white/[0.02] px-3 py-2.5 text-xs text-slate-400">Worktree 检查</div>
      </div>

      <div class="mt-6 px-5 text-[10px] font-bold tracking-[0.14em] text-slate-500">WORKSPACE</div>
      <div class="mt-2 flex-1 space-y-2 overflow-y-auto px-4 pb-4">
        <Show when={roots().length > 0} fallback={<div class="rounded-xl border border-dashed border-white/10 p-3 text-[11px] text-slate-500">等待 Bridge 授权目录…</div>}>
          <For each={roots()}>
            {(root) => (
              <div class="rounded-xl border border-white/5 bg-[#101722] p-3">
                <div class="flex items-center justify-between gap-2">
                  <span class="truncate text-xs font-medium text-slate-200">{root.alias}</span>
                  <span class={`rounded-full px-1.5 py-0.5 text-[9px] font-semibold ${root.read_only ? "bg-indigo-400/10 text-indigo-200" : "bg-emerald-400/10 text-emerald-200"}`}>{root.read_only ? "只读" : "可写"}</span>
                </div>
                <div class="mt-1 truncate font-mono text-[10px] text-slate-500">{root.path}</div>
              </div>
            )}
          </For>
        </Show>
      </div>

      <Separator class="bg-white/5" />
      <div class="flex items-center gap-2.5 p-4">
        <div class="grid size-7 place-items-center rounded-full bg-slate-700 text-[10px] font-bold text-white">棕</div>
        <div>
          <div class="text-[11px] font-medium text-slate-200">brown</div>
          <div class="text-[10px] text-slate-500">local operator</div>
        </div>
      </div>
    </aside>
  )
}
