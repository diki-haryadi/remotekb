<#
.SYNOPSIS
  Build rkb-server.exe di PC Windows ini, dan (opsional) pasang agar jalan otomatis saat login.

.DESCRIPTION
  - Jika Rust belum ada, rustup-init diunduh dari https://win.rustup.rs dan dipasang
    dengan toolchain GNU, yang membawa linker sendiri (tidak perlu Visual Studio).
  - Build: cargo build --release -p rkb-server
  - Dengan -Install (jalankan PowerShell sebagai Administrator):
      * salin exe ke C:\RemoteKB
      * buat aturan Windows Firewall untuk TCP 24850 (jaringan Private/Domain)
      * buat tugas Task Scheduler "RemoteKB" yang jalan saat login dengan hak tertinggi

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File windows\build.ps1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File windows\build.ps1 -Install -Key "kunci-panjang-anda"
#>
param(
    [switch]$Install,
    [string]$Key,
    [string]$InstallDir = "C:\RemoteKB",
    [int]$Port = 24850
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$toolchain = "stable-x86_64-pc-windows-gnu"

function Find-Cargo {
    $cmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $path = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $path) { return $path }
    return $null
}

function Test-Admin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# Check -Install arguments before spending minutes on a build.
if ($Install) {
    if (-not (Test-Admin)) {
        throw "-Install perlu PowerShell yang dijalankan sebagai Administrator."
    }
    if (-not $Key -or $Key.Length -lt 8) {
        throw "-Install perlu -Key dengan minimal 8 karakter."
    }
    if ($Key.Contains('"')) {
        throw "Kunci tidak boleh mengandung tanda kutip ganda."
    }
}

# 1. Rust toolchain.
$cargo = Find-Cargo
if (-not $cargo) {
    Write-Host "Rust belum terpasang. Mengunduh rustup-init dari https://win.rustup.rs ..."
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $installer = Join-Path $env:TEMP "rustup-init.exe"
    Invoke-WebRequest -Uri "https://win.rustup.rs/x86_64" -OutFile $installer -UseBasicParsing
    & $installer -y --profile minimal --default-host x86_64-pc-windows-gnu --default-toolchain stable
    if ($LASTEXITCODE -ne 0) { throw "Instalasi Rust gagal." }
    $cargo = Find-Cargo
    if (-not $cargo) { throw "cargo tidak ditemukan setelah instalasi Rust." }
}
$rustup = Join-Path (Split-Path -Parent $cargo) "rustup.exe"
Write-Host "Memastikan toolchain $toolchain tersedia ..."
& $rustup toolchain install $toolchain --profile minimal
if ($LASTEXITCODE -ne 0) { throw "Gagal memasang toolchain $toolchain." }

# 2. Build.
Write-Host "Build rkb-server (release) ..."
Push-Location $root
try {
    & $cargo "+$toolchain" build --release -p rkb-server
    if ($LASTEXITCODE -ne 0) { throw "Build gagal." }
}
finally {
    Pop-Location
}
$exe = Join-Path $root "target\release\rkb-server.exe"
if (-not (Test-Path $exe)) { throw "Tidak menemukan $exe setelah build." }
Write-Host ""
Write-Host "Build selesai: $exe"

if (-not $Install) {
    Write-Host ""
    Write-Host "Jalankan server:"
    Write-Host "  & `"$exe`" --key `"kunci-panjang-anda`""
    Write-Host "Atau pasang otomatis (PowerShell Administrator):"
    Write-Host "  powershell -ExecutionPolicy Bypass -File windows\build.ps1 -Install -Key `"kunci-panjang-anda`""
    exit 0
}

# 3. Install.
$target = Join-Path $InstallDir "rkb-server.exe"
Get-Process rkb-server -ErrorAction SilentlyContinue | Stop-Process -Force
Stop-ScheduledTask -TaskName "RemoteKB" -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item $exe $target -Force
Write-Host "Disalin ke $target"

Get-NetFirewallRule -DisplayName "RemoteKB" -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule -DisplayName "RemoteKB" -Direction Inbound -Program $target `
    -Protocol TCP -LocalPort $Port -Action Allow -Profile Private, Domain | Out-Null
Write-Host "Aturan firewall 'RemoteKB' dibuat (TCP $Port, jaringan Private/Domain)."

$user = "$env:USERDOMAIN\$env:USERNAME"
$action = New-ScheduledTaskAction -Execute $target -Argument "--key `"$Key`" --port $Port" -WorkingDirectory $InstallDir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
Register-ScheduledTask -TaskName "RemoteKB" -Action $action -Trigger $trigger `
    -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName "RemoteKB"
Write-Host "Tugas 'RemoteKB' dibuat dan dijalankan; server akan aktif otomatis setiap login."

$profiles = Get-NetConnectionProfile | Where-Object { $_.NetworkCategory -eq "Public" }
if ($profiles) {
    Write-Host ""
    Write-Host "PERHATIAN: jaringan berikut berstatus Public, firewall akan memblokir koneksi dari Mac:"
    $profiles | ForEach-Object { Write-Host "  - $($_.Name) ($($_.InterfaceAlias))" }
    Write-Host "Ubah ke Private di Settings > Network & internet, atau jalankan:"
    Write-Host "  Set-NetConnectionProfile -InterfaceAlias `"<nama>`" -NetworkCategory Private"
}

$ips = Get-NetIPAddress -AddressFamily IPv4 |
    Where-Object { $_.IPAddress -notlike "127.*" -and $_.IPAddress -notlike "169.254.*" } |
    Select-Object -ExpandProperty IPAddress
Write-Host ""
Write-Host "Selesai. Di Mac jalankan (pakai salah satu IP ini: $($ips -join ', ')):"
Write-Host "  rkb-mac <IP> --key <kunci yang sama>"
