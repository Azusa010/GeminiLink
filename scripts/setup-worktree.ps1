<#
.SYNOPSIS
    Create an isolated Git worktree for Gemini Task so you can dual-wield
    Antigravity (main working tree) and Gemini Task (dedicated worktree) with zero conflicts.
.EXAMPLE
    .\scripts\setup-worktree.ps1 -RepoPath "C:\Projects\my-app" -BranchName "gemini/work"
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$RepoPath,

    [string]$BranchName = "gemini/work",

    [string]$WorktreeSuffix = "-gemini"
)

$ErrorActionPreference = "Stop"

$resolvedRepo = (Resolve-Path $RepoPath).Path
$parentDir = Split-Path -Parent $resolvedRepo
$repoName = Split-Path -Leaf $resolvedRepo
$worktreePath = Join-Path $parentDir "$repoName$WorktreeSuffix"

Write-Host "[GeminiLink] Creating isolated Git worktree..." -ForegroundColor Cyan
Write-Host "  Main repo (Antigravity): $resolvedRepo"
Write-Host "  Worktree  (Gemini Task): $worktreePath"
Write-Host "  Branch:                  $BranchName"

Push-Location $resolvedRepo
try {
    $branchExists = git branch --list $BranchName
    if ($branchExists) {
        git worktree add $worktreePath $BranchName
    } else {
        git worktree add -b $BranchName $worktreePath
    }
} finally {
    Pop-Location
}

Write-Host "`n[OK] Worktree ready at: $worktreePath" -ForegroundColor Green
Write-Host "Next step: Initialize GeminiLink config pointing to this worktree:" -ForegroundColor Yellow
Write-Host "  .\geminilink.exe --init `"$worktreePath`""
