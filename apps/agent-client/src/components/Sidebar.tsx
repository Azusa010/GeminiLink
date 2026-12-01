import { For, Show } from "solid-js"
import type { BridgeMode, BridgeStatus, RootInfo } from "@ui/lib/types"
import { cursorLabel, deviceLabel, tunnelLabel } from "@ui/lib/statusText"

function rootsOf(status: BridgeStatus | null): RootInfo[] {
  return (status?.tokens ?? []).flatMap((token) => token.roots ?? [])
}

export function OperationsSummary(props: { mode: BridgeMode; status: BridgeStatus | null; cursor: string; polling: boolean }) {
  return (
    <section data-operations-summary class="grid shrink-0 grid-cols-2 gap-2">
      <div class="min-w-0 border-2 border-[var(--line)] bg-[var(--paper)] px-2.5 py-2 text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">MODE</div>
        <div data-field="mode" class="mt-0.5 truncate text-sm font-black uppercase">{props.mode}</div>
      </div>
      <div class="min-w-0 border-2 border-[var(--line)] bg-[var(--paper)] px-2.5 py-2 text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">CURSOR</div>
        <div data-field="cursor" class="mt-0.5 break-all font-mono text-xs font-black">{cursorLabel(props.cursor, props.polling)}</div>
      </div>
      <div class="min-w-0 border-2 border-[var(--line)] bg-[var(--paper)] px-2.5 py-2 text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">DEVICE</div>
        <div data-field="device" class="mt-0.5 break-words text-xs font-black">{deviceLabel(props.status)}</div>
      </div>
      <div class="min-w-0 border-2 border-[var(--line)] bg-[var(--paper)] px-2.5 py-2 text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
        <div class="editorial-mono text-[9px] font-black text-[var(--accent-2)]">TUNNEL</div>
        <div data-field="tunnel" class="mt-0.5 break-words text-xs font-black">{tunnelLabel(props.status)}</div>
      </div>
    </section>
  )
}

export function Sidebar(props: { mode: BridgeMode; status: BridgeStatus | null; cursor: string; polling: boolean }) {
  const roots = () => rootsOf(props.status)
  return (
    <aside data-sidebar class="relative flex min-h-0 flex-1 flex-col">
      <div class="pointer-events-none absolute inset-0 overflow-hidden" aria-hidden="true">
        <div class="halftone-pink absolute -left-28 top-4 h-[430px] w-[430px] rounded-full opacity-80" />
        <div class="absolute -left-10 top-28 h-72 w-72 rounded-full bg-white/25 blur-[1px]" />
        <div class="halftone-cyan absolute left-24 top-52 h-52 w-52 rounded-full opacity-70" />
        <div class="absolute left-2 top-14 h-40 w-64 rounded-full border-[3px] border-white/70" />
      </div>

      <div data-sidebar-scroll class="relative z-10 min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
        <div class="flex min-h-full flex-col">
          <div class="w-fit border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2 text-[10px] font-black tracking-[0.18em] text-[var(--ink)] shadow-[4px_5px_0_var(--shadow)]">
            GEMINILINK / TASK MODE
          </div>

          <h1 class="editorial-hero editorial-display max-w-full font-black text-[var(--hero-text)]">
            Every visit<br />leaves a wake.
          </h1>
          <p class="mt-4 max-w-[430px] text-[15px] font-semibold leading-7 text-[var(--hero-text)]">
            不是 dashboard。是一条能看见 Agent 行动痕迹的时间线。
          </p>
          <p class="mt-2 max-w-[410px] text-xs leading-5 text-[var(--hero-muted)]">
            Google clarity × Silage editorial texture × Gemini motion
          </p>

          <div class="mt-6 hidden max-w-[520px] space-y-3 xl:block">
            <div class="flex rotate-[-1.5deg] items-center justify-between border-2 border-[var(--line)] bg-[var(--paper)] px-5 py-3 text-[var(--ink)] shadow-[7px_8px_0_var(--shadow)]">
              <span class="editorial-display text-3xl font-extrabold">One footprint.</span>
              <span class="halftone-pink block h-12 w-28 shrink-0 border border-[var(--line)]" />
            </div>
            <div class="ml-10 flex rotate-[1deg] items-center justify-between border-2 border-[var(--line)] bg-[var(--paper)] px-5 py-3 text-[var(--ink)] shadow-[7px_8px_0_var(--shadow)]">
              <span class="editorial-display text-3xl font-extrabold">Then a crowd.</span>
              <span class="halftone-cyan block h-12 w-28 shrink-0 border border-[var(--line)]" />
            </div>
          </div>

          <div class="mt-auto pt-6">
            <div class="editorial-mono mb-2 text-[10px] font-black text-[var(--hero-muted)]">
              WORKSPACE WAKE · {cursorLabel(props.cursor, props.polling)} · {props.mode}
            </div>
            <Show when={roots().length > 0} fallback={
              <div class="w-fit border-2 border-[var(--line)] bg-[var(--paper)] px-4 py-3 text-xs font-bold text-[var(--ink)] shadow-[6px_7px_0_var(--shadow)]">
                等待 Bridge 授权目录…
              </div>
            }>
              <div class="flex max-w-full flex-col gap-2 pb-1">
                <For each={roots()}>
                  {(root) => (
                    <div class="w-full border-2 border-[var(--line)] bg-[var(--paper)] px-3 py-2 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)]">
                      <div class="flex items-center justify-between gap-2">
                        <span class="text-xs font-black">{root.alias}</span>
                        <span class="shrink-0 text-[9px] font-bold uppercase tracking-[0.12em] text-[var(--muted)]">{root.read_only ? "read only" : "writable"}</span>
                      </div>
                      <div data-field="root-path" class="mt-1 break-all font-mono text-[10px] leading-4 text-[var(--muted)]">{root.path}</div>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </div>
        </div>
      </div>
    </aside>
  )
}
