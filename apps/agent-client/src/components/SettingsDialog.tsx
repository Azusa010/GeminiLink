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
      <DialogTrigger class="inline-flex h-7 items-center rounded-lg border border-white/10 bg-white/[0.03] px-2.5 text-xs font-medium text-slate-300 transition hover:bg-white/10">
        连接设置
      </DialogTrigger>
      <DialogContent class="border-white/10 bg-[#101722] text-slate-200 ring-white/10 sm:max-w-md">
        <DialogHeader>
          <DialogTitle class="text-slate-100">GeminiLink Bridge 连接</DialogTitle>
          <DialogDescription class="text-slate-400">填写本地或 Cloudflare Tunnel 暴露的 Bridge 地址和访问 token。</DialogDescription>
        </DialogHeader>
        <div class="space-y-4">
          <label class="block">
            <span class="mb-1.5 block text-xs font-medium text-slate-300">Bridge URL</span>
            <Input value={baseUrl()} onInput={(event) => setBaseUrl(event.currentTarget.value)} class="border-white/10 bg-black/20 text-slate-100" placeholder="http://127.0.0.1:18790" />
          </label>
          <label class="block">
            <span class="mb-1.5 block text-xs font-medium text-slate-300">Access token</span>
            <Input value={token()} type="password" autocomplete="off" onInput={(event) => setToken(event.currentTarget.value)} class="border-white/10 bg-black/20 text-slate-100" placeholder="保存在本地客户端" />
          </label>
          <div class="rounded-xl border border-white/5 bg-black/20 p-3 text-[11px] leading-5 text-slate-500">
            默认使用 polling-v1：POST /api/agent/messages 发送消息，GET /api/agent/events 拉取事件。接口不存在时客户端会进入预览模式。
          </div>
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <Button variant="outline" size="sm" class="border-white/10 bg-transparent text-slate-300 hover:bg-white/10" onClick={() => setOpen(false)}>取消</Button>
          <Button variant="secondary" size="sm" class="bg-white/10 text-slate-200 hover:bg-white/15" onClick={() => { save(); props.onReconnect() }}>保存并重连</Button>
          <Button size="sm" class="bg-indigo-500 hover:bg-indigo-400" onClick={save}>保存</Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
