import { createSignal, untrack } from "solid-js"
import type { BridgeConfig } from "@ui/lib/types"
import { Button } from "@ui/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from "@ui/components/ui/dialog"
import { Input } from "@ui/components/ui/input"

export function SettingsDialog(props: { config: BridgeConfig; onSave: (config: BridgeConfig) => void; onReconnect: () => void }) {
  const [open, setOpen] = createSignal(false)
  const [baseUrl, setBaseUrl] = createSignal(untrack(() => props.config.baseUrl))
  const [token, setToken] = createSignal(untrack(() => props.config.token))

  function save() {
    props.onSave({ baseUrl: baseUrl(), token: token() })
    setOpen(false)
  }

  return (
    <Dialog open={open()} onOpenChange={(nextOpen) => {
      if (nextOpen) {
        setBaseUrl(props.config.baseUrl)
        setToken(props.config.token)
      }
      setOpen(nextOpen)
    }}>
      <DialogTrigger class="editorial-button inline-flex h-9 items-center px-3 text-xs font-black">
        连接设置
      </DialogTrigger>
      <DialogContent class="hard-card border-[var(--line)] bg-[var(--paper)] text-[var(--ink)] ring-[var(--line)] sm:max-w-md">
        <DialogHeader>
          <DialogTitle class="editorial-display text-3xl font-extrabold text-[var(--ink)]">Bridge 连接</DialogTitle>
          <DialogDescription class="font-semibold text-[var(--muted)]">填写本地或 Cloudflare Tunnel 暴露的 Bridge 地址和访问 token。</DialogDescription>
        </DialogHeader>
        <div class="space-y-4">
          <label class="block">
            <span class="mb-1.5 block text-xs font-black uppercase tracking-[0.1em] text-[var(--muted)]">Bridge URL</span>
            <Input value={baseUrl()} onInput={(event) => setBaseUrl(event.currentTarget.value)} class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" placeholder="http://127.0.0.1:18790" />
          </label>
          <label class="block">
            <span class="mb-1.5 block text-xs font-black uppercase tracking-[0.1em] text-[var(--muted)]">Access token</span>
            <Input value={token()} type="password" autocomplete="off" onInput={(event) => setToken(event.currentTarget.value)} class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" placeholder="保存在本地客户端" />
          </label>
          <div class="border-2 border-dashed border-[var(--line)] bg-[var(--paper-soft)] p-3 text-[11px] font-semibold leading-5 text-[var(--muted)]">
            默认使用 polling-v1：POST /api/agent/messages 发送消息，GET /api/agent/events 拉取事件。接口不存在时客户端会进入预览模式。
          </div>
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <Button variant="outline" size="sm" class="editorial-button h-9 text-xs font-black" onClick={() => setOpen(false)}>取消</Button>
          <Button variant="secondary" size="sm" class="editorial-button h-9 text-xs font-black" onClick={() => { save(); props.onReconnect() }}>保存并重连</Button>
          <Button size="sm" class="brand-gradient h-9 rounded-lg border-2 border-[var(--line)] text-xs font-black text-white shadow-[3px_4px_0_rgba(0,0,0,.35)]" onClick={save}>保存</Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
