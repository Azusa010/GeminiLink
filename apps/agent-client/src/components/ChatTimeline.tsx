import { createEffect, For, Show } from "solid-js"
import type { ChatItem } from "@ui/lib/types"
import { OperationCard } from "./OperationCard"
import { Badge } from "@ui/components/ui/badge"

function initial(role: string) {
  return role === "user" ? "U" : "AI"
}

function formatTime(value: string) {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
}

export function ChatTimeline(props: { items: ChatItem[]; notice: string; gapNotice?: string; onDismissGap?: () => void }) {
  let scroller: HTMLDivElement | undefined
  let stickToBottom = true
  createEffect(
    () => props.items.length,
    () => queueMicrotask(() => {
      if (scroller && stickToBottom) scroller.scrollTop = scroller.scrollHeight
    }),
  )

  return (
    <div
      ref={scroller}
      class="flex-1 overflow-y-auto px-5 py-6"
      onScroll={() => {
        if (!scroller) return
        stickToBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 96
      }}
    >
      <div class="mx-auto flex max-w-3xl flex-col gap-5">
        <Show when={props.gapNotice}>
          <div class="flex items-start gap-3 rounded-2xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-xs leading-5 text-amber-100">
            <div class="min-w-0 flex-1">{props.gapNotice}</div>
            <button
              type="button"
              class="shrink-0 rounded-md px-2 py-1 text-[10px] font-semibold text-amber-200/80 transition hover:bg-amber-300/10 hover:text-amber-50"
              onClick={() => props.onDismissGap?.()}
            >
              关闭
            </button>
          </div>
        </Show>
        <Show when={props.notice}>
          <div class="rounded-2xl border border-yellow-400/20 bg-yellow-400/10 px-4 py-3 text-xs leading-5 text-yellow-100">
            {props.notice}
          </div>
        </Show>
        <For each={props.items}>
          {(item) => (
            <Show
              when={item.type === "message"}
              fallback={<OperationCard operation={item.operation ?? { action: "operation", target: "", status: item.status || "ok", summary: item.content }} />}
            >
              <div class={`flex gap-3 ${item.role === "user" ? "justify-end" : ""}`}>
                <Show when={item.role !== "user"}>
                  <div class="grid size-8 shrink-0 place-items-center rounded-xl bg-gradient-to-br from-indigo-400 to-emerald-400 text-[10px] font-black text-slate-950">GL</div>
                </Show>
                <div class={item.role === "user" ? "max-w-[78%]" : "max-w-[84%]"}>
                  <div class={["mb-1.5 flex items-center gap-2 text-[10px] text-slate-500", { "justify-end": item.role === "user" }]}>
                    <span class="font-semibold text-slate-400">{item.role === "user" ? "You" : "Gemini Agent"}</span>
                    <span>{formatTime(item.created_at)}</span>
                    <Show when={item.status && item.status !== "ok"}>
                      <Badge variant="outline" class="h-4 px-1.5 text-[9px]">{item.status}</Badge>
                    </Show>
                  </div>
                  <div class={`whitespace-pre-wrap break-words rounded-2xl px-4 py-3 text-sm leading-6 shadow-lg shadow-black/10 ${item.role === "user" ? "bg-[#242339] text-slate-100" : "border border-white/5 bg-[#101824] text-slate-200"}`}>
                    {item.content}
                  </div>
                </div>
                <Show when={item.role === "user"}>
                  <div class="grid size-8 shrink-0 place-items-center rounded-xl bg-slate-700 text-[10px] font-bold text-white">{initial(item.role)}</div>
                </Show>
              </div>
            </Show>
          )}
        </For>
      </div>
    </div>
  )
}
