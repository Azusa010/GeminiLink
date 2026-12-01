import { For, Show } from "solid-js"
import type { BridgeMode, BridgeStatus, RootInfo } from "@ui/lib/types"

function rootsOf(status: BridgeStatus | null): RootInfo[] {
  return (status?.tokens ?? []).flatMap((token) => token.roots ?? [])
}

export function Sidebar(props: { mode: BridgeMode; status: BridgeStatus | null; cursor: string; polling: boolean }) {
  const roots = () => rootsOf(props.status)
  return (
    <aside class="relative min-h-0 flex-1 overflow-y-auto">
      <div class="halftone-pink absolute -left-28 top-4 h-[430px] w-[430px] rounded-full opacity-80" />
      <div class="absolute -left-10 top-28 h-72 w-72 rounded-full bg-white/25 blur-[1px]" />
      <div class="halftone-cyan absolute left-24 top-52 h-52 w-52 rounded-full opacity-70" />
      <div class="absolute left-2 top-14 h-40 w-64 rounded-full border-[3px] border-white/70" />

      <div class="relative z-10 flex min-h-full flex-col">
        <div class="w-fit border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2 text-[10px] font-black tracking-[0.18em] text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
          GEMINILINK / TASK MODE
        </div>

        <h1 class="editorial-display mt-9 max-w-[520px] text-[clamp(3.1rem,6vw,5.7rem)] font-black leading-[0.94] text-[var(--hero-text)]">
          Every visit<br />leaves a wake.
        </h1>
        <p class="mt-5 max-w-[430px] text-[15px] font-semibold leading-7 text-[var(--hero-text)]">
          不是 dashboard。是一条能看见 Agent 行动痕迹的时间线。
        </p>
        <p class="mt-2 max-w-[410px] text-xs leading-5 text-[var(--hero-muted)]">
          Google clarity × Silage editorial texture × Gemini motion
        </p>

        <div class="mt-8 grid max-w-[520px] grid-cols-3 gap-3">
          <div class="border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2.5 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)]">
            <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">MODE</div>
            <div class="mt-1 truncate text-sm font-black uppercase">{props.mode}</div>
          </div>
          <div class="border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2.5 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)]">
            <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">CURSOR</div>
            <div class="mt-1 truncate font-mono text-sm font-black">{props.polling ? props.cursor : "paused"}</div>
          </div>
          <div class="border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2.5 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)]">
            <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">ROOTS</div>
            <div class="mt-1 text-sm font-black">{roots().length || "—"}</div>
          </div>
        </div>

        <div class="mt-8 hidden max-w-[520px] space-y-3 xl:block">
          <div class="flex rotate-[-1.5deg] items-center justify-between border-2 border-[var(--line)] bg-[var(--paper)] px-5 py-3 text-[var(--ink)] shadow-[7px_8px_0_var(--shadow)]">
            <span class="editorial-display text-3xl font-extrabold">One footprint.</span>
            <span class="halftone-pink block h-12 w-28 border border-[var(--line)]" />
          </div>
          <div class="ml-10 flex rotate-[1deg] items-center justify-between border-2 border-[var(--line)] bg-[var(--paper)] px-5 py-3 text-[var(--ink)] shadow-[7px_8px_0_var(--shadow)]">
            <span class="editorial-display text-3xl font-extrabold">Then a crowd.</span>
            <span class="halftone-cyan block h-12 w-28 border border-[var(--line)]" />
          </div>
        </div>

        <div class="mt-auto pt-7">
          <div class="editorial-mono mb-2 text-[10px] font-black text-[var(--hero-muted)]">WORKSPACE WAKE</div>
          <Show when={roots().length > 0} fallback={
            <div class="w-fit rotate-[-1deg] border-2 border-[var(--line)] bg-[var(--paper)] px-4 py-3 text-xs font-bold text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)]">
              等待 Bridge 授权目录…
            </div>
          }>
            <div class="flex max-w-[560px] flex-wrap gap-2">
              <For each={roots()}>
                {(root, index) => (
                  <div class={`border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)] ${index() % 2 ? "rotate-[1deg]" : "rotate-[-1deg]"}`}>
                    <div class="max-w-44 truncate text-xs font-black">{root.alias}</div>
                    <div class="mt-0.5 text-[9px] font-bold uppercase tracking-[0.12em] text-[var(--muted)]">{root.read_only ? "read only" : "writable"}</div>
                    <div class="mt-0.5 max-w-44 truncate font-mono text-[9px] text-[var(--muted)]" title={root.path}>{root.path}</div>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
      </div>
    </aside>
  )
}
