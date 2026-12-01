import type { BridgeMode } from "@ui/lib/types"

const labels: Record<BridgeMode, string> = {
  checking: "检查中",
  live: "ONLINE",
  preview: "预览模式",
  offline: "OFFLINE",
  paused: "已暂停",
}

const styles: Record<BridgeMode, string> = {
  checking: "border-yellow-400/30 bg-yellow-400/10 text-yellow-200",
  live: "border-emerald-400/30 bg-emerald-400/10 text-emerald-200",
  preview: "border-yellow-400/30 bg-yellow-400/10 text-yellow-200",
  offline: "border-red-400/30 bg-red-400/10 text-red-200",
  paused: "border-slate-400/30 bg-slate-400/10 text-slate-300",
}

const dots: Record<BridgeMode, string> = {
  checking: "bg-yellow-300",
  live: "bg-emerald-300 shadow-[0_0_10px_rgba(52,211,153,.8)]",
  preview: "bg-yellow-300",
  offline: "bg-red-300",
  paused: "bg-slate-400",
}

export function StatusPill(props: { mode: BridgeMode; class?: string }) {
  return (
    <span class={`inline-flex h-7 w-fit items-center gap-2 rounded-full border px-2.5 text-[11px] font-semibold tracking-wide ${styles[props.mode]} ${props.class ?? ""}`}>
      <span class={`size-1.5 rounded-full ${dots[props.mode]}`} />
      {labels[props.mode]}
    </span>
  )
}
