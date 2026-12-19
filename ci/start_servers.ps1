# Seed a fake Bedrock server folder and the 1.5.1-style config, then start two
# CI SFTP servers on it: a fast one on 2222 for tests and a slow one on 2223
# (0.5 s per request) for the launch checks.
#
# The runner stops background processes when a step ends, so every step that
# needs the servers dot-sources this script first. Seeding runs once per job.
$ErrorActionPreference = "Stop"
$tools = Split-Path -Parent $PSCommandPath
$server = Join-Path $env:RUNNER_TEMP "mcb-server"
$logs = Join-Path $env:RUNNER_TEMP "mcb-logs"
New-Item -ItemType Directory -Force -Path $server, $logs | Out-Null

# The server speaks POSIX paths; D:\a\_temp\mcb-server is /d/a/_temp/mcb-server.
$full = (Resolve-Path $server).Path
$wire = "/" + $full.Substring(0, 1).ToLower() + $full.Substring(2).Replace("\", "/")
$env:MCB_REMOTE = $wire
$env:MCB_LOGS = $logs

if (-not (Test-Path (Join-Path $server "server.properties"))) {
    python (Join-Path $tools "seed_server.py") $server $wire 2222 $env:SFTP_USER $env:SFTP_PASSWORD
    if ($LASTEXITCODE -ne 0) { throw "seeding failed" }
}

function Test-Port($port) {
    try { (New-Object Net.Sockets.TcpClient("127.0.0.1", $port)).Close(); return $true }
    catch { return $false }
}

foreach ($s in @(@{ Port = 2222; Delay = "0"; Name = "fast" }, @{ Port = 2223; Delay = "0.5"; Name = "slow" })) {
    if (Test-Port $s.Port) { continue }
    $argList = @(
        (Join-Path $tools "sftp_server.py"), "--port", $s.Port, "--home", $wire,
        "--user", $env:SFTP_USER, "--password", "`"$($env:SFTP_PASSWORD)`"",
        "--delay", $s.Delay, "--log", (Join-Path $logs "sftp-$($s.Name).log")
    )
    Start-Process python -ArgumentList $argList -WindowStyle Hidden `
        -RedirectStandardOutput (Join-Path $logs "sftp-$($s.Name).out") `
        -RedirectStandardError (Join-Path $logs "sftp-$($s.Name).err.txt")
}

foreach ($port in 2222, 2223) {
    $up = $false
    for ($i = 0; $i -lt 30 -and -not $up; $i++) {
        $up = Test-Port $port
        if (-not $up) { Start-Sleep -Seconds 1 }
    }
    if (-not $up) {
        Get-Content (Join-Path $logs "*.err.txt") -ErrorAction SilentlyContinue
        throw "SFTP server on port $port did not start"
    }
}
Write-Host "SFTP servers up; remote root $wire"
