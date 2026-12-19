# Launch a built app, watch its main window for hangs, screenshot it, close it.
#
# Fails when the app exits early, never shows a window, or its window stops
# answering Windows messages ("Not Responding") for longer than -MaxHangSeconds.
param(
    [Parameter(Mandatory = $true)] [string] $Exe,
    [Parameter(Mandatory = $true)] [string] $Screenshot,
    [int] $Seconds = 45,
    [int] $MaxHangSeconds = 5,
    # Optional diagnostics script run (with python) after the screenshot.
    [string] $Probe = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

$name = [IO.Path]::GetFileNameWithoutExtension($Exe)
$proc = Start-Process -FilePath $Exe -PassThru
Write-Host "Started $Exe (pid $($proc.Id))"

$windowSeen = $false
$hang = 0
$worstHang = 0
$samples = @()
for ($i = 0; $i -lt $Seconds; $i++) {
    Start-Sleep -Seconds 1
    # PyInstaller --onefile runs the app in a child process with the same name,
    # so look for whichever process owns the window.
    $procs = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
    if ($procs.Count -eq 0) {
        Write-Host "::error::$name exited after $i s (exit code $($proc.ExitCode))"
        exit 1
    }
    $win = $procs | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($null -eq $win) { $samples += "-"; continue }
    $windowSeen = $true
    if ($win.Responding) { $hang = 0; $samples += "R" }
    else { $hang++; $samples += "H"; if ($hang -gt $worstHang) { $worstHang = $hang } }
}

Write-Host "Window responsiveness, 1 s per sample (R ok, H not responding, - no window yet):"
Write-Host ($samples -join "")
Write-Host "Longest hang: $worstHang s"

$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$bmp.Save($Screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Write-Host "Screenshot saved to $Screenshot"

if ($Probe) {
    Write-Host "::group::Diagnostics ($Probe)"
    python $Probe
    Write-Host "::endgroup::"
}

Get-Process -Name $name -ErrorAction SilentlyContinue | Stop-Process -Force

if (-not $windowSeen) { Write-Host "::error::$name never showed a window"; exit 1 }
if ($worstHang -gt $MaxHangSeconds) {
    Write-Host "::error::$name stopped responding for $worstHang s (limit $MaxHangSeconds s)"
    exit 1
}
Write-Host "$name ran for $Seconds s; longest hang $worstHang s"
exit 0
