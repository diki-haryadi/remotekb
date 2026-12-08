# RemoteKB — keyboard & trackpad Mac untuk mini PC Windows

Pakai keyboard dan trackpad MacBook langsung untuk mengontrol mini PC Windows
lewat jaringan (seperti KVM software). Ditulis dengan Rust, tanpa dependensi
GUI.

```
┌──────────── Mac ────────────┐    TCP 24850, terenkripsi    ┌────────── Windows ──────────┐
│ rkb-mac                     │ ───────────────────────────▶ │ rkb-server                  │
│ event tap Quartz: keyboard, │   ChaCha20-Poly1305 + kunci   │ SendInput: keyboard, mouse, │
│ trackpad, klik, scroll      │   bersama (PSK)               │ scroll                      │
└─────────────────────────────┘                               └─────────────────────────────┘
```

RustDesk dipakai untuk **memasang dan menjalankan** `rkb-server` di mini PC.
Setelah itu input dari Mac dikirim langsung, jadi responsnya lebih cepat
daripada lewat jendela RustDesk. Layar Windows tetap bisa dilihat lewat
RustDesk atau monitor yang tersambung ke mini PC.

## Struktur

| Folder        | Isi                                                        |
|---------------|------------------------------------------------------------|
| `proto/`      | Protokol: format pesan, handshake kunci bersama, enkripsi  |
| `mac-client/` | `rkb-mac` — menangkap input di Mac                         |
| `win-server/` | `rkb-server` — menyuntikkan input di Windows               |

## 1. Build

Di Mac:

```bash
cargo build --release -p rkb-mac
```

Untuk `rkb-server.exe`, pilih salah satu:

**A. Cross-compile dari Mac** (butuh mingw-w64):

```bash
brew install mingw-w64
```

```bash
rustup target add x86_64-pc-windows-gnu
```

```bash
cargo build --release -p rkb-server --target x86_64-pc-windows-gnu
```

Hasilnya: `target/x86_64-pc-windows-gnu/release/rkb-server.exe`.

**B. Build di mini PC** (lewat RustDesk), memakai `windows/build.ps1`:

1. Di Mac, `dist/RemoteKB-src.zip` berisi seluruh source (tanpa `target/`).
   Kirim lewat RustDesk → **File Transfer** ke mini PC, misalnya ke folder
   Downloads.
2. Di mini PC, buka **PowerShell sebagai Administrator** dan jalankan:

   ```powershell
   Expand-Archive "$HOME\Downloads\RemoteKB-src.zip" -DestinationPath C:\RemoteKB-src -Force
   cd C:\RemoteKB-src
   powershell -ExecutionPolicy Bypass -File windows\build.ps1 -Install -Key "kunci-panjang-anda"
   ```

Skrip ini:
- memasang Rust otomatis jika belum ada (toolchain GNU, tidak perlu Visual
  Studio);
- mem-build `rkb-server.exe`;
- menyalinnya ke `C:\RemoteKB`;
- membuat aturan firewall TCP 24850;
- membuat tugas Task Scheduler "RemoteKB" yang jalan saat login dengan hak
  Administrator.

Di akhir, skrip mencetak IP mini PC. Tanpa `-Install`, skrip hanya mem-build
dan langkah 2 di bawah bisa dilewati.

Kunci tersimpan di argumen tugas Task Scheduler. Saat login, jendela konsol
server akan terbuka; boleh di-minimize, jangan ditutup.

## 2. Pasang di mini PC lewat RustDesk

1. Buka koneksi RustDesk ke mini PC → **File Transfer**, kirim
   `rkb-server.exe` ke misalnya `C:\RemoteKB\`.
2. Di mini PC (lewat jendela RustDesk), buka PowerShell:

   ```powershell
   C:\RemoteKB\rkb-server.exe --key "kunci-rahasia-panjang-anda"
   ```

3. Jika Windows Firewall bertanya, izinkan untuk jaringan **Private**.
4. Server mencetak alamat IP-nya, misalnya `rkb-mac 192.168.1.50 --key <kunci>`.

Agar otomatis jalan saat login, buat tugas di **Task Scheduler**: trigger
"At log on", action menjalankan `rkb-server.exe` dengan argumen `--key ...`,
centang **Run with highest privileges** (lihat catatan admin di bawah).

## 3. Jalankan di Mac

```bash
./target/release/rkb-mac 192.168.1.50 --key "kunci-rahasia-panjang-anda"
```

Saat pertama kali, beri izin aplikasi terminal Anda di **System Settings →
Privacy & Security → Accessibility** dan **Input Monitoring**, lalu jalankan
ulang.

Setelah muncul `✔ Terhubung`:

- **⌃⌥R (Control + Option + R)** — pindah kontrol Mac ⇄ Windows.
- Saat mengontrol Windows, kursor Mac dibekukan dan disembunyikan, dan semua
  ketikan, klik, scroll dua jari, dan klik kanan (tap dua jari) masuk ke
  Windows.
- Jika koneksi putus, kontrol otomatis kembali ke Mac dan semua tombol yang
  sedang ditekan di Windows dilepas.

Kunci juga bisa diberikan lewat variabel lingkungan `RKB_KEY` agar tidak
tersimpan di riwayat shell.

### Opsi `rkb-mac`

| Opsi               | Default | Fungsi                                                         |
|--------------------|---------|----------------------------------------------------------------|
| `--speed <x>`      | 1.0     | Pengali kecepatan kursor                                       |
| `--scroll <x>`     | 2.0     | Pengali scroll trackpad (unit wheel Windows per piksel)        |
| `--invert-scroll`  | mati    | Membalik arah scroll                                           |
| `--raw-modifiers`  | mati    | ⌘ → tombol Windows, ⌃ → Ctrl (default: ⌘ → Ctrl, ⌃ → Windows) |

Default-nya ⌘C/⌘V/⌘Z/⌘Tab-style shortcut berperilaku seperti di Mac, karena
⌘ dikirim sebagai Ctrl. ⌥ menjadi Alt.

### Opsi `rkb-server`

| Opsi           | Default   | Fungsi                                          |
|----------------|-----------|-------------------------------------------------|
| `--key`        | (wajib)   | Kunci bersama, minimal 8 karakter               |
| `--bind`       | `0.0.0.0` | Alamat yang didengarkan                         |
| `--port`       | `24850`   | Port TCP                                        |
| `--dry-run`    | mati      | Cetak event, tidak menyuntikkan (untuk tes)     |

## Uji coba tanpa Windows

```bash
cargo run -p rkb-server -- --key kunci-tes-123 --dry-run
```

```bash
cargo run -p rkb-mac -- 127.0.0.1 --key kunci-tes-123
```

Tekan ⌃⌥R lalu ketik/geser trackpad: server mencetak event yang akan
dikirim ke Windows. Tekan ⌃⌥R lagi untuk kembali.

## Keamanan

- Handshake HMAC-SHA256 dua arah: hanya klien dengan kunci yang sama yang
  diterima, dan klien hanya mau bicara dengan server yang memegang kunci itu.
- Semua event dienkripsi ChaCha20-Poly1305 dengan kunci sesi baru tiap
  koneksi; frame yang diubah, diulang, atau ditukar urutannya ditolak.
  Ketikan (termasuk password) tidak lewat jaringan sebagai teks biasa.
- Pakai kunci panjang dan acak. Jangan buka port 24850 ke internet; untuk
  akses dari luar rumah, gunakan VPN seperti Tailscale/WireGuard.

## Batasan yang perlu diketahui

- **Jendela admin / UAC**: Windows memblokir input dari proses biasa ke
  jendela yang berjalan sebagai Administrator. Jalankan `rkb-server` sebagai
  Administrator agar bisa mengetik di jendela tersebut.
- **Layar login, layar UAC, dan Ctrl+Alt+Del** ada di desktop aman Windows
  yang tidak bisa disentuh `SendInput`. Gunakan RustDesk untuk itu.
- **Tombol F1–F12 di keyboard MacBook** secara default mengirim kontrol
  kecerahan/volume ke macOS dan tidak diteruskan. Tahan **fn** untuk
  mengirim F1–F12, atau aktifkan "Use F1, F2, etc. keys as standard function
  keys" di pengaturan keyboard Mac.
- Gestur trackpad tiga/empat jari dan pinch-zoom tidak diterjemahkan; saat
  mengontrol Windows, gestur ini ditahan agar tidak memicu aksi di Mac
  (beberapa gestur sistem seperti Mission Control mungkin tetap lolos).
- Kecepatan kursor di Windows juga dipengaruhi pengaturan "Pointer speed" /
  "Enhance pointer precision" di Windows; sesuaikan dengan `--speed`.
