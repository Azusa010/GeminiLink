import type { BridgeMode } from "@ui/lib/types"

const labels: Record<BridgeMode, string> = {
  checking: "检查中",
  live: "ONLINE",
  preview: "预览模式",
  offline: "OFFLINE",
  paused: "已暂停",
}

const dots: Record<BridgeMode, string> = {
  checking: "bg-[var(--accent-3)]",
  live: "bg-[var(--good)] shadow-[0_0_10px_var(--good)]",
  preview: "bg-[var(--warn)]",
  offline: "bg-[var(--bad)]",
  paused: "bg-[var(--faint)]",
}

const backgrounds: Record<BridgeMode, string> = {
  checking: "color-mix(in srgb, var(--accent-3) 22%, var(--paper))",
  live: "color-mix(in srgb, var(--good) 20%, var(--paper))",
  preview: "color-mix(in srgb, var(--warn) 24%, var(--paper))",
  offline: "color-mix(in srgb, var(--bad) 24%, var(--paper))",
  paused: "color-mix(in srgb, var(--faint) 18%, var(--paper))",
}

export function statusSurface(mode: BridgeMode) {
  return backgrounds[mode]
}

export function StatusPill(props: { mode: BridgeMode; class?: string }) {
  return (
    <span
      data-field="status-pill"
      class={`inline-flex h-8 w-fit items-center gap-2 border-2 border-[var(--line)] px-2.5 text-[11px] font-black uppercase tracking-[0.08em] text-[var(--ink)] shadow-[3px_4px_0_var(--shadow)] ${props.class ?? ""}`}
      style={{ background: statusSurface(props.mode) }}
    >
      <span class={`size-2 rounded-full ${dots[props.mode]}`} />
      {labels[props.mode]}
    </span>
  )
}
