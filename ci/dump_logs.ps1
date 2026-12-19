# Print the CI server logs and screenshots into the job log, so they can be
# read without downloading the artifact. Screenshots are printed as base64
# JPEG between BEGIN/END markers.
$ErrorActionPreference = "Continue"
$logs = Join-Path $env:RUNNER_TEMP "mcb-logs"
if (-not (Test-Path $logs)) { Write-Host "No CI logs"; exit 0 }
Add-Type -AssemblyName System.Drawing

foreach ($f in Get-ChildItem $logs -File | Where-Object { $_.Extension -in ".log", ".txt", ".json" }) {
    Write-Host "::group::$($f.Name)"
    Get-Content $f.FullName -Encoding utf8 -Tail 300 | ForEach-Object { Write-Host $_ }
    Write-Host "::endgroup::"
}

$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq "image/jpeg" }
$params = New-Object System.Drawing.Imaging.EncoderParameters 1
$params.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 70L
foreach ($f in Get-ChildItem $logs -Filter *.png) {
    $img = [System.Drawing.Image]::FromFile($f.FullName)
    $ms = New-Object IO.MemoryStream
    $img.Save($ms, $codec, $params)
    $img.Dispose()
    $b64 = [Convert]::ToBase64String($ms.ToArray())
    Write-Host "::group::screenshot $($f.Name) (base64 JPEG)"
    Write-Host "BEGIN-SCREENSHOT $($f.BaseName)"
    for ($i = 0; $i -lt $b64.Length; $i += 4000) { Write-Host $b64.Substring($i, [Math]::Min(4000, $b64.Length - $i)) }
    Write-Host "END-SCREENSHOT $($f.BaseName)"
    Write-Host "::endgroup::"
}
