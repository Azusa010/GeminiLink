import { createSignal, For, onSettled, Show } from "solid-js"
import type { BridgeConfig, BridgeStatus } from "@ui/lib/types"
import { AGENT_API, apiFetch, configureNativeBridge, defaultBaseUrl, normalizeBaseUrl } from "@ui/lib/bridge"
import {
  TUNNEL_CHOICES,
  WIZARD_STORAGE_KEY,
  buildConnectionPrompt,
  connectionDeviceName,
  connectionUrl,
  parseWizardPrefs,
  previewConnectionPrompt,
  probeFailureMessage,
  rootConfigSnippet,
  rootsFromStatus,
  serializeWizardPrefs,
  shouldAutoOpenWizard,
  tokenAfterProbe,
  tunnelLaunchCommand,
  tunnelLaunchNote,
  type TunnelChoice,
  type WizardPrefs,
} from "@ui/lib/wizard"
import { Button } from "@ui/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from "@ui/components/ui/dialog"
import { Input } from "@ui/components/ui/input"
import "./connection-wizard.css"

const STEPS = [
  { title: "桥接地址与 token", description: "检测正在运行的 GeminiLink，或手动填写桌面客户端使用的地址和 token。" },
  { title: "授权目录", description: "查看当前 token 的 roots。需要新增目录时，复制 JSON 后自行写入 geminilink.json。" },
  { title: "隧道", description: "查看 quick / named / ssh 的运行状态，并记下要使用的现有启动方式。" },
  { title: "复制连接信息", description: "复制与本地控制台相同的一段文字，粘贴到 Gemini Task。" },
] as const

const TUNNEL_LABELS: Record<TunnelChoice, { title: string; detail: string }> = {
  quick: { title: "Quick", detail: "Cloudflare Quick Tunnel，免账号。" },
  named: { title: "Named", detail: "固定域名，需要 named_tunnel_token。" },
  ssh: { title: "SSH", detail: "localhost.run，免装 cloudflared。" },
}

function readPrefs(): WizardPrefs {
  try {
    return parseWizardPrefs(localStorage.getItem(WIZARD_STORAGE_KEY))
  } catch {
    return parseWizardPrefs(null)
  }
}

function writePrefs(prefs: WizardPrefs) {
  try {
    localStorage.setItem(WIZARD_STORAGE_KEY, serializeWizardPrefs(prefs))
  } catch {
    // The wizard still works for this session if storage is blocked.
  }
}

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    // Some webviews reject clipboard writes; the selection fallback covers that.
  }
  try {
    const area = document.createElement("textarea")
    area.value = text
    area.setAttribute("readonly", "true")
    area.style.position = "fixed"
    area.style.opacity = "0"
    document.body.appendChild(area)
    area.focus()
    area.select()
    const ok = document.execCommand("copy")
    area.remove()
    return ok
  } catch {
    return false
  }
}

export function ConnectionWizard(props: {
  config: BridgeConfig
  onSave: (config: BridgeConfig) => void
  onReconnect: () => void
}) {
  const initialPrefs = readPrefs()
  const [open, setOpen] = createSignal(false)
  const [step, setStep] = createSignal(0)
  const [baseUrl, setBaseUrl] = createSignal("")
  const [token, setToken] = createSignal("")
  const [status, setStatus] = createSignal<BridgeStatus | null>(null)
  const [probeError, setProbeError] = createSignal("")
  const [probeNote, setProbeNote] = createSignal("")
  const [probing, setProbing] = createSignal(false)
  const [tunnelChoice, setTunnelChoice] = createSignal<TunnelChoice>(initialPrefs.tunnelMode)
  const [draftAlias, setDraftAlias] = createSignal("workspace")
  const [draftPath, setDraftPath] = createSignal("")
  const [draftReadOnly, setDraftReadOnly] = createSignal(false)
  const [copyNotice, setCopyNotice] = createSignal("")
  const [revealPrompt, setRevealPrompt] = createSignal(false)
  let probeGeneration = 0
  let bridgeChain: Promise<void> = Promise.resolve()
  let closingForSave = false

  function enqueueBridge(task: () => Promise<void>) {
    const run = bridgeChain.then(task, task)
    bridgeChain = run.then(() => undefined, () => undefined)
    return run
  }

  const roots = () => rootsFromStatus(status())
  const target = () => connectionUrl(status(), baseUrl())
  const deviceName = () => connectionDeviceName(status())
  const prompt = () => buildConnectionPrompt({ url: target().url, token: token().trim(), deviceName: deviceName() })
  const preview = () => previewConnectionPrompt({ url: target().url, token: token(), deviceName: deviceName() })
  const draftSnippet = () => rootConfigSnippet({ alias: draftAlias(), path: draftPath(), readOnly: draftReadOnly() })

  function remember() {
    writePrefs({ seen: true, tunnelMode: tunnelChoice() })
  }

  function openWizard() {
    if (open()) return
    closingForSave = false
    begin()
    setOpen(true)
  }

  function closeWizard() {
    if (closingForSave) {
      closingForSave = false
      return
    }
    if (!open()) return
    probeGeneration += 1
    const saved = props.config
    void enqueueBridge(async () => {
      await configureNativeBridge(saved).catch(() => undefined)
    })
    remember()
    setOpen(false)
  }

  function begin() {
    const prefs = readPrefs()
    setStep(0)
    setBaseUrl(props.config.baseUrl || defaultBaseUrl())
    setToken(props.config.token)
    setStatus(null)
    setProbeError("")
    setProbeNote("")
    setCopyNotice("")
    setRevealPrompt(false)
    setTunnelChoice(prefs.tunnelMode)
    setDraftAlias("workspace")
    setDraftPath("")
    setDraftReadOnly(false)
    void detect()
  }

  async function detect() {
    const generation = ++probeGeneration
    const saved = props.config
    const candidate = {
      baseUrl: normalizeBaseUrl(baseUrl()) || defaultBaseUrl(),
      token: token().trim(),
    }
    setBaseUrl(candidate.baseUrl)
    setProbing(true)
    setProbeError("")
    setProbeNote("")
    await enqueueBridge(async () => {
      if (generation !== probeGeneration) return
      let configured = false
      try {
        await configureNativeBridge(candidate)
        configured = true
        const data = await apiFetch<BridgeStatus>(candidate, AGENT_API.status)
        if (generation !== probeGeneration) return
        setStatus(data)
        const filled = tokenAfterProbe(token(), data)
        setToken(filled.token)
        setProbeNote(filled.note)
      } catch (error) {
        if (generation !== probeGeneration) return
        setStatus(null)
        setProbeError(probeFailureMessage(error))
      } finally {
        if (configured && generation === probeGeneration) {
          await configureNativeBridge(saved).catch(() => undefined)
        }
        if (generation === probeGeneration) setProbing(false)
      }
    })
  }

  function finish() {
    const next = {
      baseUrl: normalizeBaseUrl(baseUrl()) || defaultBaseUrl(),
      token: token().trim(),
    }
    closingForSave = true
    probeGeneration += 1
    remember()
    setOpen(false)
    void enqueueBridge(async () => {
      props.onSave(next)
      await configureNativeBridge(next).catch(() => undefined)
      props.onReconnect()
    })
  }

  function move(delta: number) {
    setCopyNotice("")
    setStep((current) => Math.min(STEPS.length - 1, Math.max(0, current + delta)))
  }

  async function copy(text: string, success: string) {
    const ok = await copyText(text)
    setRevealPrompt(!ok && text === prompt())
    setCopyNotice(ok ? success : "复制失败，请手动选择下面的文本。")
  }

  onSettled(() => {
    if (shouldAutoOpenWizard(readPrefs(), props.config.token)) openWizard()
  })

  return (
    <Dialog open={open()} onOpenChange={(next) => {
      if (next) openWizard()
      else closeWizard()
    }}>
      <DialogTrigger class="editorial-button connection-wizard-trigger inline-flex h-9 shrink-0 items-center px-3 text-xs font-black">
        连接向导
      </DialogTrigger>
      <DialogContent class="connection-wizard hard-card max-h-[min(42rem,calc(100vh-2rem))] overflow-y-auto border-[var(--line)] bg-[var(--paper)] text-[var(--ink)] ring-[var(--line)] sm:max-w-xl">
        <DialogHeader>
          <DialogTitle class="editorial-display text-3xl font-extrabold text-[var(--ink)]">启动和连接向导</DialogTitle>
          <DialogDescription class="connection-wizard-muted font-semibold text-[var(--muted)]">
            {STEPS[step()].description} 不修改 geminilink.json，也不代替现有启动脚本。
          </DialogDescription>
        </DialogHeader>

        <ol class="flex flex-wrap gap-1.5">
          <For each={STEPS}>
            {(item, index) => (
              <li class={`rounded-full px-2 py-0.5 text-[11px] ${index() === step() ? "connection-wizard-soft font-semibold" : "connection-wizard-muted"}`}>
                {index() + 1}. {item.title}
              </li>
            )}
          </For>
        </ol>

        <Show when={step() === 0}>
          <div class="space-y-3">
            <label class="block">
              <span class="mb-1.5 block text-xs font-medium">Bridge URL</span>
              <Input value={baseUrl()} onInput={(event) => setBaseUrl(event.currentTarget.value)} placeholder="http://127.0.0.1:18790" autocomplete="off" class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" />
            </label>
            <label class="block">
              <span class="mb-1.5 block text-xs font-medium">Access token</span>
              <Input value={token()} type="password" autocomplete="off" onInput={(event) => setToken(event.currentTarget.value)} placeholder="留空时可从本机控制台填入" class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" />
            </label>
            <div class="flex items-center gap-2">
              <Button type="button" size="sm" variant="outline" disabled={probing()} onClick={() => void detect()}>
                {probing() ? "检测中…" : "检测本机 Bridge"}
              </Button>
              <Show when={status()}>
                <span class="text-[11px] connection-wizard-muted">
                  {status()?.device_name || "本地设备"} · {status()?.bind_addr || "地址未知"}
                </span>
              </Show>
            </div>
            <Show when={probeNote()}>
              <p class="connection-wizard-soft rounded-lg p-2.5 text-[11px] leading-5">{probeNote()}</p>
            </Show>
            <Show when={probeError()}>
              <p class="rounded-lg border border-destructive/40 bg-destructive/10 p-2.5 text-[11px] leading-5 text-destructive">{probeError()}</p>
            </Show>
          </div>
        </Show>

        <Show when={step() === 1}>
          <div class="space-y-3">
            <Show when={roots().length > 0} fallback={
              <div class="connection-wizard-soft rounded-lg p-3 text-[11px] leading-5">
                还没有检测到授权目录。roots 写在 geminilink.json 的 tokens[].roots，也可以用 <span class="font-mono">geminilink --init &lt;目录&gt;</span> 生成。下面的示例来自 geminilink.example.json，不是当前配置。
                <pre class="mt-2 overflow-x-auto font-mono text-[10px] leading-4">{rootConfigSnippet({
                  alias: "workspace",
                  path: "C:\\Users\\YourName\\Projects\\my-app-gemini",
                  readOnly: false,
                })}</pre>
              </div>
            }>
              <ul class="space-y-2">
                <For each={roots()}>
                  {(root) => (
                    <li class="connection-wizard-soft rounded-lg px-3 py-2">
                      <div class="flex items-center justify-between gap-2">
                        <span class="truncate text-xs font-medium">{root.alias}</span>
                        <span class="text-[10px]">{root.readOnly ? "只读" : "可写"}</span>
                      </div>
                      <div class="mt-1 truncate font-mono text-[10px] connection-wizard-muted">{root.path}</div>
                      <Show when={root.tokenName}>
                        <div class="mt-1 text-[10px] connection-wizard-muted">{root.tokenName}</div>
                      </Show>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
            <div class="space-y-2">
              <div class="text-xs font-medium">准备一段可粘贴的 root</div>
              <div class="grid gap-2 sm:grid-cols-[8rem_1fr]">
                <Input value={draftAlias()} aria-label="目录别名" onInput={(event) => setDraftAlias(event.currentTarget.value)} placeholder="alias" class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" />
                <Input value={draftPath()} aria-label="目录路径" onInput={(event) => setDraftPath(event.currentTarget.value)} placeholder="C:\Projects\my-app-gemini" class="border-2 border-[var(--line)] bg-[var(--paper-soft)] text-[var(--ink)] shadow-none" />
              </div>
              <label class="flex items-center gap-2 text-[11px]">
                <input type="checkbox" checked={draftReadOnly()} onChange={(event) => setDraftReadOnly(event.currentTarget.checked)} />
                只读
              </label>
              <pre class="connection-wizard-soft overflow-x-auto rounded-lg p-2.5 font-mono text-[10px] leading-4">{draftSnippet()}</pre>
              <Button type="button" size="sm" variant="outline" disabled={!draftPath().trim()} onClick={() => void copy(draftSnippet(), "已复制 root JSON。粘贴进 tokens[].roots 后重启 geminilink。")}>
                复制 root JSON
              </Button>
            </div>
          </div>
        </Show>

        <Show when={step() === 2}>
          <div class="space-y-3">
            <div class="connection-wizard-soft rounded-lg p-3 text-[11px] leading-5">
              <Show when={status()?.tunnel} fallback={<span>尚未检测到隧道。先在上一步确认 Bridge 已启动，或直接选择下次要用的模式。</span>}>
                <div>当前运行：<span class="font-mono">{status()?.tunnel?.mode || "unknown"} / {status()?.tunnel?.status || "unknown"}</span></div>
                <div class="mt-1 break-all font-mono">{status()?.tunnel?.public_url || "还没有公网地址"}</div>
              </Show>
            </div>
            <div class="grid gap-2">
              <For each={TUNNEL_CHOICES}>
                {(mode) => (
                  <label class={`flex cursor-pointer items-start gap-2 rounded-lg border p-2.5 text-xs ${tunnelChoice() === mode ? "connection-wizard-soft" : "border-transparent"}`}>
                    <input
                      type="radio"
                      name="geminilink-tunnel"
                      class="mt-0.5"
                      value={mode}
                      checked={tunnelChoice() === mode}
                      onChange={() => setTunnelChoice(mode)}
                    />
                    <span>
                      <span class="font-medium">{TUNNEL_LABELS[mode].title}</span>
                      <span class="mt-0.5 block connection-wizard-muted">{TUNNEL_LABELS[mode].detail}</span>
                    </span>
                  </label>
                )}
              </For>
            </div>
            <p class="text-[11px] leading-5 connection-wizard-muted">{tunnelLaunchNote(tunnelChoice())}</p>
            <pre class="connection-wizard-soft overflow-x-auto rounded-lg p-2.5 font-mono text-[11px]">{tunnelLaunchCommand(tunnelChoice())}</pre>
            <Button type="button" size="sm" variant="outline" onClick={() => void copy(tunnelLaunchCommand(tunnelChoice()), "已复制启动命令。")}>
              复制启动命令
            </Button>
          </div>
        </Show>

        <Show when={step() === 3}>
          <div class="space-y-3">
            <pre class="connection-wizard-soft overflow-x-auto whitespace-pre-wrap rounded-lg p-3 font-mono text-[11px] leading-5">{revealPrompt() ? prompt() : preview()}</pre>
            <p class="text-[11px] leading-5 connection-wizard-muted">
              <Show when={target().source === "tunnel"} fallback={
                <span>还没有公网隧道地址，当前 URL 是{target().source === "bind" ? "本机监听地址" : "客户端里填写的地址"}。Gemini 网页版访问不到本机地址，隧道 running 后请重新检测。</span>
              }>
                <span>URL 使用当前隧道公网地址。预览里的 token 已打码，剪贴板中是完整 token。</span>
              </Show>
            </p>
            <Show when={!token().trim()}>
              <p class="text-[11px] leading-5 text-destructive">token 仍为空。可以先复制，但 Gemini Task 无法认证。</p>
            </Show>
            <div class="flex flex-wrap gap-2">
              <Button type="button" size="sm" onClick={() => void copy(prompt(), "已复制连接信息，可粘贴到 Gemini Task。")}>复制连接信息</Button>
              <Button type="button" size="sm" variant="outline" onClick={finish}>保存并完成</Button>
            </div>
          </div>
        </Show>

        <Show when={copyNotice()}>
          <p class="text-[11px] connection-wizard-muted" role="status">{copyNotice()}</p>
        </Show>

        <div class="flex justify-between gap-2 pt-1">
          <Button type="button" size="sm" variant="ghost" disabled={step() === 0} onClick={() => move(-1)}>上一步</Button>
          <Show when={step() < STEPS.length - 1}>
            <Button type="button" size="sm" variant="outline" onClick={() => move(1)}>下一步</Button>
          </Show>
        </div>
      </DialogContent>
    </Dialog>
  )
}
