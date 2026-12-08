# RemoteKB — keyboard & trackpad Mac untuk komputer lain

Pakai keyboard dan trackpad MacBook untuk mengontrol PC **Windows** atau
**Linux** lewat jaringan, seperti KVM software. Ditulis dengan Rust, dengan
aplikasi desktop (egui) dan ikon tray di ketiga OS.

```
┌──────────── Mac ────────────┐   TCP 24850, terenkripsi   ┌──────── Windows / Linux ────────┐
│ RemoteKB.app (klien)        │ ─────────────────────────▶ │ RemoteKB (server)               │
│ event tap: keyboard,        │  ChaCha20-Poly1305 + kunci  │ Windows: SendInput              │
│ trackpad, klik, scroll      │  bersama (PSK)              │ Linux: /dev/uinput (X11/Wayland)│
└─────────────────────────────┘                             └─────────────────────────────────┘
```

## Unduh

Ambil file dari halaman **Releases** repo ini:

| OS      | File                              | Isi                                         |
|---------|-----------------------------------|---------------------------------------------|
| Windows | `RemoteKB-windows-x86_64.zip`     | `remotekb.exe` (aplikasi tray), `rkb-server.exe` (CLI) |
| Linux   | `RemoteKB-linux-x86_64.tar.gz`    | `remotekb`, `rkb-server`, `install-linux.sh` |
| macOS   | `RemoteKB-macos-universal.zip`    | `RemoteKB.app` (Apple silicon + Intel)      |
| macOS   | `rkb-mac-macos-universal.tar.gz`  | `rkb-mac` (CLI)                             |

Binari di-build otomatis oleh GitHub Actions ([.github/workflows/build.yml](.github/workflows/build.yml))
setiap ada tag `v*`.

## Windows (komputer yang dikontrol)

Buka **PowerShell sebagai Administrator**, lalu:

```powershell
git clone https://github.com/diki-haryadi/remotekb.git C:\remotekb
powershell -ExecutionPolicy Bypass -File C:\remotekb\windows\install.ps1 -Key "kunci-panjang-anda"
```

[windows/install.ps1](windows/install.ps1) mengunduh rilis terbaru (tidak perlu
Rust), memasang ke `C:\RemoteKB`, menyimpan kunci, membuka firewall TCP 24850,
dan membuat tugas Task Scheduler agar RemoteKB jalan di tray setiap login
dengan hak Administrator (supaya bisa mengetik di jendela admin juga).

## Linux (komputer yang dikontrol)

```bash
tar xzf RemoteKB-linux-x86_64.tar.gz && cd RemoteKB-linux-x86_64
```

```bash
./install-linux.sh
```

Skrip ini memasang program ke `~/.local/bin`, memberi akses `/dev/uinput`
lewat grup `uinput` (butuh sudo), membuka port di `ufw` jika aktif, dan
menambah entri di menu aplikasi. **Logout lalu login sekali**, kemudian buka
RemoteKB dari menu. Dari source: jalankan `scripts/install-linux.sh` (akan
build dengan cargo).

Ikon tray memakai StatusNotifierItem: langsung jalan di KDE, XFCE,
Cinnamon, dll. Di GNOME pasang ekstensi *AppIndicator and KStatusNotifierItem
Support*. Tanpa tray, aplikasi tetap jalan sebagai jendela biasa.

## macOS (komputer pengontrol)

Dari source (disarankan untuk Mac Anda sendiri):

```bash
INSTALL=1 scripts/bundle-macos.sh
```

Atau unduh `RemoteKB-macos-universal.zip`, ekstrak, pindahkan ke Applications.
Karena belum di-notarize, buka pertama kali dengan klik kanan → **Open**.

Saat pertama kali dibuka, beri izin di **System Settings → Privacy & Security**:
**Accessibility** dan **Input Monitoring** untuk RemoteKB (tombol "Minta izin"
ada di aplikasi), lalu izinkan akses **Local Network** jika ditanya.

## Memakai aplikasinya

Ikon tray berwarna menunjukkan status:

| Warna  | Artinya                                              |
|--------|------------------------------------------------------|
| abu-abu| berhenti / tidak tersambung                          |
| oranye | server menunggu Mac / Mac sedang menghubungkan       |
| hijau  | tersambung                                           |
| biru   | Mac sedang mengontrol komputer lain                  |

**Server (Windows/Linux)** — jendela menampilkan alamat yang harus dimasukkan
di Mac, Mac mana yang tersambung, tombol mulai/hentikan, kunci (lihat, salin,
acak baru), port, autostart saat login, dan log. Menu tray: buka jendela,
mulai/hentikan server, keluar. Menutup jendela tidak menghentikan server.

**Klien (Mac)** — isi alamat komputer tujuan dan kunci yang sama, klik
**Sambungkan**, lalu tekan **Control + Option + R** (atau tombol "Kontrol
komputer lain", atau menu tray) untuk pindah kontrol. Kecepatan kursor,
kecepatan scroll, arah scroll, dan ⌘→Ctrl bisa diubah langsung saat
tersambung. Bagian "Izin macOS" menunjukkan izin yang masih kurang.

Pengaturan disimpan di `config.json` di folder konfigurasi pengguna
(`%APPDATA%\RemoteKB`, `~/Library/Application Support/RemoteKB`,
`~/.config/RemoteKB`).

## Command line

Tanpa GUI, untuk server headless atau skrip:

```bash
rkb-server --key "kunci-panjang-anda" [--port 24850] [--dry-run]
```

```bash
rkb-mac 192.168.1.50 --key "kunci-panjang-anda" [--speed 1.5] [--scroll 3] [--invert-scroll] [--raw-modifiers]
```

Kunci juga bisa lewat variabel lingkungan `RKB_KEY`. Di repo ini,
`./run-mac.sh <ip>` membaca kunci dari `.env`.

## Build dari source

```bash
cargo build --release --workspace
```

| Crate          | Folder        | Isi                                                     |
|----------------|---------------|---------------------------------------------------------|
| `rkb-proto`    | `proto/`      | Protokol: pesan, handshake kunci bersama, enkripsi      |
| `rkb-server`   | `server/`     | Library + CLI server (Windows SendInput, Linux uinput)  |
| `rkb-mac`      | `mac-client/` | Library + CLI klien macOS (Quartz event tap)            |
| `rkb-app`      | `app/`        | Aplikasi desktop `remotekb` (eframe/egui + tray)        |

Catatan Windows: aplikasi GUI perlu toolchain MSVC (Visual Studio Build
Tools) untuk di-build; toolchain GNU tidak punya `dlltool` yang dibutuhkan
eframe. [windows/build.ps1](windows/build.ps1) tetap bisa mem-build CLI
`rkb-server` dengan toolchain GNU. Paling mudah: pakai rilis dari GitHub.

## Keamanan

- Handshake HMAC-SHA256 dua arah: hanya klien dengan kunci yang sama yang
  diterima, dan klien hanya bicara dengan server yang memegang kunci itu.
- Semua event dienkripsi ChaCha20-Poly1305 dengan kunci sesi baru tiap
  koneksi; frame yang diubah, diulang, atau ditukar urutannya ditolak.
- Kunci disimpan di `config.json` milik pengguna (izin 0600 di macOS/Linux).
- Jangan buka port 24850 ke internet; untuk akses dari luar, pakai VPN
  seperti Tailscale/WireGuard.

## Batasan

- Layar login Windows, jendela UAC, dan Ctrl+Alt+Del ada di desktop aman yang
  tidak bisa disentuh `SendInput`; pakai RustDesk untuk itu.
- Di MacBook, tahan **fn** untuk mengirim F1–F12.
- Gestur tiga/empat jari dan pinch-zoom tidak diteruskan.
- Linux butuh akses `/dev/uinput` (lihat di atas).
