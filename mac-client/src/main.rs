//! RemoteKB macOS client: forwards this Mac's keyboard and trackpad to a
//! Windows PC running `rkb-server`. Press ⌃⌥R (Control+Option+R) to switch
//! control between the Mac and Windows.

#[cfg(not(target_os = "macos"))]
compile_error!("rkb-mac only builds on macOS");

mod capture;
mod ffi;
mod keymap;

use std::io::{self, Read};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;
use rkb_proto::{Msg, Psk, ACK, DEFAULT_PORT};

use capture::{Capture, Settings};

const PING_EVERY: Duration = Duration::from_secs(2);
const DEAD_AFTER: Duration = Duration::from_secs(6);
const RETRY_EVERY: Duration = Duration::from_secs(2);

/// Use this Mac's keyboard and trackpad on a Windows PC.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Address of the Windows PC, e.g. 192.168.1.50 or 192.168.1.50:24850
    host: String,
    /// Shared key; must match the one given to rkb-server
    #[arg(long, env = "RKB_KEY", hide_env_values = true)]
    key: String,
    /// Pointer speed multiplier
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    /// Trackpad scroll multiplier (Windows wheel units per pixel)
    #[arg(long, default_value_t = 2.0)]
    scroll: f64,
    /// Reverse the scroll direction
    #[arg(long)]
    invert_scroll: bool,
    /// Send Command as the Windows key and Control as Ctrl, instead of the
    /// default Command→Ctrl / Control→Windows
    #[arg(long)]
    raw_modifiers: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let addr = if args.host.contains(':') { args.host.clone() } else { format!("{}:{DEFAULT_PORT}", args.host) };

    if !ffi::accessibility_trusted() {
        eprintln!(
            "Izin Accessibility belum diberikan untuk aplikasi terminal ini.\n\
             Buka System Settings → Privacy & Security → Accessibility (dan Input Monitoring),\n\
             aktifkan Terminal/iTerm yang menjalankan rkb-mac, lalu jalankan ulang."
        );
    }

    println!("RemoteKB: menghubungkan ke {addr} …  (Ctrl+C untuk keluar)");
    let (tx, rx) = mpsc::channel();
    let connected = Arc::new(AtomicBool::new(false));
    let psk = Psk::from_passphrase(&args.key);
    {
        let connected = Arc::clone(&connected);
        let addr = addr.clone();
        thread::spawn(move || network_loop(&addr, &psk, &rx, &connected));
    }

    let settings = Settings {
        speed: args.speed,
        scroll: args.scroll,
        invert_scroll: args.invert_scroll,
        mac_shortcuts: !args.raw_modifiers,
    };
    let capture = Box::into_raw(Box::new(Capture::new(settings, tx, connected)));
    let Some(tap) = ffi::create_tap(capture::tap_callback, capture.cast()) else {
        eprintln!(
            "macOS menolak membuat event tap. Beri izin Accessibility dan Input Monitoring\n\
             untuk aplikasi terminal ini di System Settings → Privacy & Security, lalu jalankan ulang."
        );
        return ExitCode::FAILURE;
    };
    // SAFETY: the tap is not running yet, so nothing else touches `capture`.
    unsafe { (*capture).tap = tap };
    ffi::run_tap(tap)
}

/// Keeps a connection to the server alive and pushes queued events over it.
fn network_loop(addr: &str, psk: &Psk, rx: &Receiver<Msg>, connected: &AtomicBool) {
    loop {
        match session(addr, psk, rx, connected) {
            Ok(()) => return,
            Err(e) => {
                if connected.swap(false, Ordering::Relaxed) {
                    eprintln!("Koneksi terputus: {e}. Mencoba lagi…");
                } else {
                    eprintln!("Tidak bisa terhubung ke {addr}: {e}. Mencoba lagi…");
                }
            }
        }
        thread::sleep(RETRY_EVERY);
    }
}

fn session(addr: &str, psk: &Psk, rx: &Receiver<Msg>, connected: &AtomicBool) -> io::Result<()> {
    let target = addr
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "address did not resolve"))?;
    let mut stream = TcpStream::connect_timeout(&target, Duration::from_secs(3))?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut writer = rkb_proto::client_handshake(&mut stream, psk)?;

    // Watch for the server's ping acknowledgements; silence means the link
    // is dead, and shutting the socket makes the next write fail at once.
    let mut watcher = stream.try_clone()?;
    watcher.set_read_timeout(Some(DEAD_AFTER))?;
    thread::spawn(move || {
        let mut byte = [0u8; 1];
        while matches!(watcher.read(&mut byte), Ok(1) if byte[0] == ACK) {}
        let _ = watcher.shutdown(Shutdown::Both);
    });

    // Events queued while offline are stale.
    while rx.try_recv().is_ok() {}
    writer.send(&mut stream, &Msg::ReleaseAll)?;
    connected.store(true, Ordering::Relaxed);
    println!("✔ Terhubung ke {addr}. Tekan ⌃⌥R (Control+Option+R) untuk mengontrol Windows.");

    // Ping on a fixed schedule, not only when idle: a steady stream of
    // pointer events must not starve the server's ACKs, or the watcher
    // above would declare a busy link dead.
    let mut next_ping = Instant::now() + PING_EVERY;
    loop {
        let wait = next_ping.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(msg) => writer.send(&mut stream, &msg)?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if Instant::now() >= next_ping {
            writer.send(&mut stream, &Msg::Ping)?;
            next_ping = Instant::now() + PING_EVERY;
        }
    }
}
