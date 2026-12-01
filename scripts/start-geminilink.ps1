<#
.SYNOPSIS
    One-click launcher for GeminiLink on Windows.
    Checks cloudflared availability, starts geminilink.exe, and opens the local dashboard.
#>
param(
    [string]$ConfigPath = "geminilink.json",
    [switch]$NoTunnel
)

$ErrorActionPreference = "Stop"

$exe = if (Test-Path ".\geminilink.exe") { ".\geminilink.exe" }
       elseif (Test-Path ".\target\release\geminilink.exe") { ".\target\release\geminilink.exe" }
       else {
           Write-Error "geminilink.exe not found. Run 'cargo build --release' first or download from GitHub Actions."
           exit 1
       }

if (-not (Test-Path $ConfigPath)) {
    Write-Host "[GeminiLink] '$ConfigPath' not found. Please enter the local folder path to authorize:" -ForegroundColor Yellow
    $folder = Read-Host "Workspace path (e.g. C:\Projects\my-app-gemini)"
    & $exe --config $ConfigPath --init $folder
}

if (-not $NoTunnel) {
    if (-not (Get-Command cloudflared -ErrorAction SilentlyContinue)) {
        Write-Host "[WARN] 'cloudflared' is not installed in PATH." -ForegroundColor Yellow
        Write-Host "Install it via winget:  winget install --id Cloudflare.cloudflared" -ForegroundColor Cyan
        Write-Host "Continuing in local-only mode (--no-tunnel)..." -ForegroundColor Yellow
        $NoTunnel = $true
    }
}

Start-Job -ScriptBlock {
    Start-Sleep -Seconds 2
    Start-Process "http://127.0.0.1:18790/_ui"
} | Out-Null

$argsList = @("--config", $ConfigPath)
if ($NoTunnel) { $argsList += "--no-tunnel" }

Write-Host "[GeminiLink] Starting server..." -ForegroundColor Green
& $exe @argsList
