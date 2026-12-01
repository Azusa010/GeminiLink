<#
.SYNOPSIS
    One-click launcher for GeminiLink on Windows.
    Supports Cloudflare Quick Tunnel, built-in auto-reconnecting SSH tunnel (localhost.run), or local-only mode.
#>
param(
    [string]$ConfigPath = "geminilink.json",
    [switch]$UseSshTunnel,
    [switch]$AllowExec,
    [switch]$NoTunnel
)

$ErrorActionPreference = "Stop"

# Refresh PATH so newly winget-installed cloudflared is detected without reopening terminal.
$machinePath = [System.Environment]::GetEnvironmentVariable("Path", "Machine")
$userPath = [System.Environment]::GetEnvironmentVariable("Path", "User")
$extraPaths = @("C:\Program Files (x86)\cloudflared", "C:\Program Files\cloudflared")
$env:Path = ($machinePath, $userPath, ($extraPaths -join ";") -join ";")

$exe = if (Test-Path ".\geminilink.exe") { ".\geminilink.exe" }
       elseif (Test-Path ".\target\release\geminilink.exe") { ".\target\release\geminilink.exe" }
       else {
           Write-Error "geminilink.exe not found. Run 'cargo build --release' first or download from GitHub Actions."
           exit 1
       }

if (-not (Test-Path $ConfigPath)) {
    Write-Host "[GeminiLink] '$ConfigPath' not found. Please enter the local folder path to authorize:" -ForegroundColor Yellow
    $folder = Read-Host "Workspace path (e.g. C:\Projects\my-app-gemini)"
    $initArgs = @("--config", $ConfigPath, "--init", $folder)
    if ($AllowExec) { $initArgs += "--allow-exec" }
    & $exe @initArgs
}

$argsList = @("--config", $ConfigPath)

if ($NoTunnel) {
    $argsList += "--no-tunnel"
} elseif ($UseSshTunnel) {
    Write-Host "[GeminiLink] Using built-in SSH tunnel (localhost.run with keepalive & auto-reconnect)..." -ForegroundColor Cyan
    $argsList += @("--tunnel-mode", "ssh")
} else {
    if (-not (Get-Command cloudflared -ErrorAction SilentlyContinue)) {
        Write-Host "[WARN] 'cloudflared' not found in PATH. Falling back to built-in SSH tunnel (localhost.run)..." -ForegroundColor Yellow
        $argsList += @("--tunnel-mode", "ssh")
    }
}

Start-Job -ScriptBlock {
    Start-Sleep -Seconds 2
    Start-Process "http://127.0.0.1:18790/_ui"
} | Out-Null

Write-Host "[GeminiLink] Starting server..." -ForegroundColor Green
Write-Host "[Tip] If trycloudflare.com is blocked or rate-limited, restart with: .\scripts\start-geminilink.ps1 -UseSshTunnel" -ForegroundColor DarkGray
& $exe @argsList
