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
    <div class="border-t border-white/5 bg-[#0b0f16]/90 px-5 py-4 backdrop-blur">
      <div class="mx-auto max-w-3xl rounded-2xl border border-white/10 bg-[#111824] p-3 shadow-2xl shadow-black/20">
        <Textarea
          value={value()}
          disabled={props.disabled}
          placeholder="Message Gemini Agent…"
          class="max-h-36 min-h-14 resize-none border-0 bg-transparent px-1.5 py-1 text-sm shadow-none focus-visible:border-transparent focus-visible:ring-0"
          onInput={(event) => setValue(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
              event.preventDefault()
              void send()
            }
          }}
        />
        <div class="mt-2 flex items-center justify-between gap-3 border-t border-white/5 pt-2.5">
          <div class="text-[10px] text-slate-500">Enter 发送 · Shift+Enter 换行 · polling bridge</div>
          <Button size="sm" class="h-8 rounded-lg bg-indigo-500 px-3 text-xs font-semibold hover:bg-indigo-400" disabled={props.disabled || sending() || !value().trim()} onClick={() => void send()}>
            {sending() ? "发送中" : "发送"}
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m22 2-7 20-4-9-9-4Z" /><path d="M22 2 11 13" /></svg>
          </Button>
        </div>
      </div>
    </div>
  )
}
