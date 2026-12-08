<#
.SYNOPSIS
  Pasang RemoteKB (aplikasi tray + server) di Windows dari rilis GitHub terbaru.

.DESCRIPTION
  Jalankan di PowerShell sebagai Administrator. Skrip ini:
    * mengunduh RemoteKB-windows-x86_64.zip dari rilis terbaru di GitHub
      (atau memakai -Zip jika file sudah ada), lalu mengekstraknya ke C:\RemoteKB
    * menyimpan kunci bersama ke %APPDATA%\RemoteKB\config.json (jika -Key diberikan)
    * membuat aturan Windows Firewall untuk remotekb.exe (TCP 24850, Private/Domain)
    * membuat tugas Task Scheduler "RemoteKB": remotekb.exe --hidden saat login,
      dengan hak tertinggi, lalu menjalankannya
  Tidak perlu Rust atau compiler.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File windows\install.ps1 -Key "kunci-panjang-anda"
#>
param(
    [string]$Key,
    [string]$Zip,
    [string]$InstallDir = "C:\RemoteKB",
    [int]$Port = 24850,
    [string]$Repo = "diki-haryadi/remotekb"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not (New-Object Security.Principal.WindowsPrincipal($identity)).IsInRole(
        [Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Jalankan PowerShell sebagai Administrator."
}
if ($Key -and $Key.Length -lt 8) { throw "Kunci minimal 8 karakter." }

# 1. Get the release archive.
if (-not $Zip) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Write-Host "Mencari rilis terbaru $Repo ..."
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" `
        -Headers @{ "User-Agent" = "remotekb-installer" }
    $asset = $release.assets | Where-Object { $_.name -eq "RemoteKB-windows-x86_64.zip" } | Select-Object -First 1
    if (-not $asset) { throw "Rilis $($release.tag_name) tidak punya RemoteKB-windows-x86_64.zip" }
    $Zip = Join-Path $env:TEMP $asset.name
    Write-Host "Mengunduh $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) MB) dari $($release.tag_name) ..."
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $Zip -UseBasicParsing
}

# 2. Stop anything running from a previous install, then unpack.
Stop-ScheduledTask -TaskName "RemoteKB" -ErrorAction SilentlyContinue
Get-Process remotekb, rkb-server -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Expand-Archive -Path $Zip -DestinationPath $InstallDir -Force
$app = Join-Path $InstallDir "remotekb.exe"
if (-not (Test-Path $app)) { throw "remotekb.exe tidak ada di arsip." }
Write-Host "Dipasang di $InstallDir"

# 3. Config: keep what is there, set the key and port.
$configDir = Join-Path $env:APPDATA "RemoteKB"
$configPath = Join-Path $configDir "config.json"
New-Item -ItemType Directory -Force -Path $configDir | Out-Null
$config = @{}
if (Test-Path $configPath) {
    (Get-Content $configPath -Raw -Encoding UTF8 | ConvertFrom-Json).PSObject.Properties |
        ForEach-Object { $config[$_.Name] = $_.Value }
}
if ($Key) { $config["key"] = $Key }
$config["port"] = $Port
$config["run_on_launch"] = $true
# UTF-8 without a byte order mark (Set-Content -Encoding UTF8 adds one in PowerShell 5).
[IO.File]::WriteAllText($configPath, ($config | ConvertTo-Json), (New-Object Text.UTF8Encoding($false)))
Write-Host "Pengaturan disimpan di $configPath"

# 4. Firewall.
Get-NetFirewallRule -DisplayName "RemoteKB*" -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule -DisplayName "RemoteKB" -Direction Inbound -Program $app `
    -Protocol TCP -LocalPort $Port -Action Allow -Profile Private, Domain | Out-Null
Write-Host "Aturan firewall 'RemoteKB' dibuat (TCP $Port)."

# 5. Start at login, with the highest privileges, hidden in the tray.
$user = "$env:USERDOMAIN\$env:USERNAME"
$action = New-ScheduledTaskAction -Execute $app -Argument "--hidden" -WorkingDirectory $InstallDir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero)
Register-ScheduledTask -TaskName "RemoteKB" -Action $action -Trigger $trigger `
    -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName "RemoteKB"
Write-Host "RemoteKB berjalan di tray dan akan aktif otomatis setiap login."

$public = Get-NetConnectionProfile | Where-Object { $_.NetworkCategory -eq "Public" }
if ($public) {
    Write-Host ""
    Write-Host "PERHATIAN: jaringan berstatus Public; firewall bisa memblokir Mac:"
    $public | ForEach-Object { Write-Host "  - $($_.Name) ($($_.InterfaceAlias))" }
}
Write-Host ""
Write-Host "Selesai. Klik ikon RemoteKB di tray untuk membuka pengaturan."
