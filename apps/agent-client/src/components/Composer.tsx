import { createSignal } from "solid-js"
import { Button } from "@ui/components/ui/button"
import { Textarea } from "@ui/components/ui/textarea"

export function Composer(props: { disabled: boolean; onSend: (content: string) => Promise<void> | void }) {
  const [value, setValue] = createSignal("")
  const [sending, setSending] = createSignal(false)

  async function send() {
    const content = value().trim()
    if (!content || props.disabled || sending()) return
    setSending(true)
    try {
      await props.onSend(content)
      setValue("")
    } finally {
      setSending(false)
    }
  }

  return (
    <div class="shrink-0 border-t-2 border-[var(--line)] bg-[var(--paper)] px-5 py-4 sm:px-7">
      <div class="mx-auto max-w-3xl rounded-[30px] border-2 border-[var(--line)] bg-[var(--composer-bg)] p-3 text-[var(--composer-text)] shadow-[6px_7px_0_var(--shadow)]">
        <Textarea
          value={value()}
          disabled={props.disabled}
          placeholder="Ask Gemini to inspect, patch, or run…"
          class="max-h-36 min-h-14 resize-none border-0 bg-transparent px-2 py-1 text-sm font-medium shadow-none [color:var(--composer-text)] focus-visible:border-transparent focus-visible:ring-0"
          onInput={(event) => setValue(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
              event.preventDefault()
              void send()
            }
          }}
        />
        <div class="mt-2 flex items-center justify-between gap-3 border-t border-current/20 pt-2.5">
          <div class="font-mono text-[10px] font-bold uppercase tracking-[0.12em] opacity-65">Enter 发送 · Shift+Enter 换行 / live polling</div>
          <Button
            size="sm"
            class="brand-gradient h-10 rounded-full border-2 border-[var(--line)] px-4 text-xs font-black text-white shadow-[3px_4px_0_rgba(0,0,0,.35)] hover:opacity-90"
            disabled={props.disabled || sending() || !value().trim()}
            onClick={() => void send()}
          >
            {sending() ? "发送中" : "发送"}
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14" /><path d="m13 6 6 6-6 6" /></svg>
          </Button>
        </div>
      </div>
    </div>
  )
}
