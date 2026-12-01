import { createEffect, For, Show } from "solid-js"
import type { ChatItem } from "@ui/lib/types"
import { OperationCard } from "./OperationCard"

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
      class="min-h-0 flex-1 overflow-y-auto px-5 py-5 sm:px-7"
      onScroll={() => {
        if (!scroller) return
        stickToBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 96
      }}
    >
      <div class="mx-auto flex max-w-3xl flex-col gap-5">
        <Show when={props.gapNotice}>
          <div class="flex items-start gap-3 border-2 border-[var(--line)] px-4 py-3 text-xs font-semibold leading-5 text-[var(--ink)] shadow-[5px_6px_0_var(--shadow)]" style={{ background: "color-mix(in srgb, var(--warn) 24%, var(--paper))" }}>
            <div class="halftone-pink mt-0.5 h-8 w-8 shrink-0 border border-[var(--line)]" />
            <div class="min-w-0 flex-1">{props.gapNotice}</div>
            <button
              type="button"
              class="editorial-button shrink-0 px-2 py-1 text-[10px] font-black"
              onClick={() => props.onDismissGap?.()}
            >
              关闭
            </button>
          </div>
        </Show>
        <Show when={props.notice}>
          <div class="border-2 border-dashed border-[var(--line)] px-4 py-3 text-xs font-semibold leading-5 text-[var(--ink)]" style={{ background: "color-mix(in srgb, var(--warn) 18%, var(--paper))" }}>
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
                  <div class="brand-gradient grid size-9 shrink-0 place-items-center rounded-full border-2 border-[var(--line)] shadow-[3px_4px_0_var(--shadow)]">
                    <svg width="17" height="17" viewBox="0 0 24 24" fill="white" aria-hidden="true"><path d="M12 2c.7 5.2 2.1 6.5 10 7-7.9.5-9.3 1.8-10 7-.7-5.2-2.1-6.5-10-7 7.9-.5 9.3-1.8 10-7Z" /></svg>
                  </div>
                </Show>
                <div class={item.role === "user" ? "max-w-[80%]" : "max-w-[86%]"}>
                  <div class={`mb-1.5 flex items-center gap-2 text-[10px] font-bold text-[var(--muted)] ${item.role === "user" ? "justify-end" : ""}`}>
                    <span class="uppercase tracking-[0.1em]">{item.role === "user" ? "You" : "Gemini Agent"}</span>
                    <span>{formatTime(item.created_at)}</span>
                    <Show when={item.status && item.status !== "ok"}>
                      <span class="border border-[var(--line)] bg-[var(--paper)] px-1.5 py-0.5 text-[9px] font-black uppercase text-[var(--ink)]">{item.status}</span>
                    </Show>
                  </div>
                  <div class={`whitespace-pre-wrap break-words rounded-[24px] px-4 py-3 text-sm leading-6 ${item.role === "user"
                    ? "border-2 border-[var(--line)] bg-[var(--user-bg)] text-[var(--user-text)] shadow-[5px_6px_0_var(--shadow)]"
                    : "border border-[var(--soft-line)] bg-[var(--assistant-bg)] text-[var(--ink)]"
                    }`}>
                    {item.content}
                  </div>
                </div>
              </div>
            </Show>
          )}
        </For>
      </div>
    </div>
  )
}
