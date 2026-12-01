<#
.SYNOPSIS
    One-click launcher for GeminiLink on Windows.
    Auto-refreshes PATH for cloudflared, starts geminilink.exe, and opens the local dashboard.
#>
param(
    [string]$ConfigPath = "geminilink.json",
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
    & $exe --config $ConfigPath --init $folder
}

if (-not $NoTunnel) {
    if (-not (Get-Command cloudflared -ErrorAction SilentlyContinue)) {
        Write-Host "[WARN] 'cloudflared' is not installed in PATH." -ForegroundColor Yellow
        Write-Host "Install via winget:  winget install --id Cloudflare.cloudflared" -ForegroundColor Cyan
        Write-Host "Or use zero-install SSH tunnel in another window:" -ForegroundColor Cyan
        Write-Host "  ssh -F NUL -o ServerAliveInterval=30 -R 80:127.0.0.1:18790 nokey@localhost.run" -ForegroundColor Cyan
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
Write-Host "[Tip] If Cloudflare Quick Tunnel returns 429 on a shared proxy IP, run in another window:" -ForegroundColor DarkGray
Write-Host "      ssh -F NUL -o ServerAliveInterval=30 -R 80:127.0.0.1:18790 nokey@localhost.run" -ForegroundColor DarkGray
& $exe @argsList
