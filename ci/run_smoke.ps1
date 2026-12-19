# Point the saved config at the slow SFTP server, launch the app, and check
# that it stayed responsive and logged in with the password from Windows
# Credential Manager (saved there the way MCBManager 1.5.1 does).
param(
    [Parameter(Mandatory = $true)] [string] $Exe,
    [Parameter(Mandatory = $true)] [string] $Label,
    [int] $Launches = 3
)
$ErrorActionPreference = "Stop"
$tools = Split-Path -Parent $PSCommandPath
. (Join-Path $tools "start_servers.ps1")

$cfgPath = Join-Path $HOME ".minecraft_addon_manager\config.json"
$cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
$cfg.sftp_port = 2223
$cfg | ConvertTo-Json -Depth 10 | Set-Content $cfgPath -Encoding utf8NoBOM
Copy-Item $cfgPath (Join-Path $env:MCB_LOGS "$Label-config-before.json")

$slowLog = Join-Path $env:MCB_LOGS "sftp-slow.log"

$probe = ""
if ($Label -eq "tauri") {
    # Lists the WebView2 processes after each launch, and reads the page's
    # console over DevTools when the runtime accepts the port argument.
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
    $probe = Join-Path $tools "webview_probe.py"
}

# The first launch runs on a fresh profile (first run after install); later
# ones reuse it, as every later start on a user's PC does.
$failed = @()
for ($n = 1; $n -le $Launches; $n++) {
    Write-Host "::group::$Label launch $n of $Launches"
    $before = @(Get-Content $slowLog -ErrorAction SilentlyContinue).Count
    & (Join-Path $tools "smoke_launch.ps1") -Exe $Exe -Probe $probe `
        -Screenshot (Join-Path $env:MCB_LOGS "$Label-launch$n-screenshot.png")
    $launchFailed = $LASTEXITCODE -ne 0

    $new = @(Get-Content $slowLog -Encoding utf8 -ErrorAction SilentlyContinue | Select-Object -Skip $before)
    Write-Host "SFTP server activity during the launch:"
    $new | Select-Object -First 40 | ForEach-Object { Write-Host "  $_" }
    $authOk = $new -contains "AUTH_OK $($env:SFTP_USER) $($env:SFTP_PASSWORD)"
    Write-Host "::endgroup::"

    if (-not $authOk) {
        Write-Host "::error::$Label launch $n never logged in to the SFTP server with the saved password (blank or stuck UI?)"
    }
    if ($launchFailed -or -not $authOk) { $failed += $n }
    else { Write-Host "$Label launch $n OK: responsive, logged in with the saved password" }
    Start-Sleep -Seconds 3
}

Copy-Item $cfgPath (Join-Path $env:MCB_LOGS "$Label-config-after.json") -ErrorAction SilentlyContinue
if ($failed.Count -gt 0) {
    Write-Host "::error::$Label failed on launch(es) $($failed -join ', ') of $Launches"
    exit 1
}
Write-Host "$Label app passed all $Launches launches"
