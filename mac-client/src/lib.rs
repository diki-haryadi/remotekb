//! RemoteKB macOS client core: captures this Mac's keyboard and trackpad
//! with a Quartz event tap and forwards them to a RemoteKB server. Used by
//! the `rkb-mac` command line and by the desktop app.
//!
//! ⌃⌥R (Control+Option+R) switches control between the Mac and the other
//! computer; [`Client::set_remote`] does the same from code.

#![cfg(target_os = "macos")]

mod capture;
mod ffi;
mod keymap;

use std::io::{self, Read};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rkb_proto::{Msg, Psk, ACK, DEFAULT_PORT};

pub use capture::Settings;
pub use ffi::permissions;

use capture::CaptureState;

const PING_EVERY: Duration = Duration::from_secs(2);
const DEAD_AFTER: Duration = Duration::from_secs(6);
const RETRY_EVERY: Duration = Duration::from_secs(2);

/// Where the client connects.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// `host` or `host:port`.
    pub host: String,
    pub key: String,
}

/// What the client is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    Connected,
    /// Connected, and input goes to the other computer.
    Controlling,
}

/// Why the client could not start.
#[derive(Debug)]
pub enum StartError {
    /// macOS refused the event tap: Accessibility / Input Monitoring is
    /// not granted to this app.
    TapRefused,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::TapRefused => write!(
                f,
                "macOS menolak menangkap input: beri izin Accessibility dan Input Monitoring \
                 di System Settings > Privacy & Security"
            ),
        }
    }
}

impl std::error::Error for StartError {}

/// State shared by the tap thread, the network thread and the owner.
pub(crate) struct Shared {
    /// Messages for the network thread; `None` tells it to stop.
    tx: Sender<Option<Msg>>,
    connected: AtomicBool,
    settings: RwLock<Settings>,
    capture: Mutex<CaptureState>,
    on_log: Box<dyn Fn(String) + Send + Sync>,
}

impl Shared {
    fn log(&self, line: impl Into<String>) {
        (self.on_log)(line.into());
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A running client. Dropping it stops capturing and disconnects.
pub struct Client {
    shared: Arc<Shared>,
    run_loop: usize,
    tap_thread: Option<JoinHandle<()>>,
}

impl Client {
    /// Starts capturing input and connecting to the server in the
    /// background. `on_log` is called from background threads.
    pub fn start(
        config: &ClientConfig,
        settings: Settings,
        on_log: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Client, StartError> {
        let addr = if config.host.contains(':') {
            config.host.trim().to_owned()
        } else {
            format!("{}:{DEFAULT_PORT}", config.host.trim())
        };
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            tx,
            connected: AtomicBool::new(false),
            settings: RwLock::new(settings),
            capture: Mutex::new(CaptureState::default()),
            on_log: Box::new(on_log),
        });

        // The tap lives on its own thread with its own run loop.
        let (ready_tx, ready_rx) = mpsc::channel();
        let tap_thread = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || {
                let user = Arc::as_ptr(&shared) as *mut std::ffi::c_void;
                let Some(tap) = ffi::Tap::new(capture::tap_callback, user) else {
                    let _ = ready_tx.send(None);
                    return;
                };
                lock(&shared.capture).tap_port = tap.port() as usize;
                let _ = ready_tx.send(Some(tap.run_loop as usize));
                tap.run();
                // `tap` is dropped (and so disabled) before `shared`.
            })
        };
        let Ok(Some(run_loop)) = ready_rx.recv() else {
            let _ = tap_thread.join();
            return Err(StartError::TapRefused);
        };

        {
            let shared = Arc::clone(&shared);
            let psk = Psk::from_passphrase(&config.key);
            thread::spawn(move || network_loop(&addr, &psk, &rx, &shared));
        }
        Ok(Client {
            shared,
            run_loop,
            tap_thread: Some(tap_thread),
        })
    }

    pub fn state(&self) -> LinkState {
        if lock(&self.shared.capture).remote {
            LinkState::Controlling
        } else if self.shared.connected.load(Ordering::Relaxed) {
            LinkState::Connected
        } else {
            LinkState::Connecting
        }
    }

    /// Hands input to the other computer (`true`) or back to the Mac.
    /// Returns whether that is now the case.
    pub fn set_remote(&self, on: bool) -> bool {
        self.shared.set_remote(&mut lock(&self.shared.capture), on)
    }

    pub fn set_settings(&self, settings: Settings) {
        *self
            .shared
            .settings
            .write()
            .unwrap_or_else(|p| p.into_inner()) = settings;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.set_remote(false);
        let _ = self.shared.tx.send(None);
        ffi::stop_run_loop(self.run_loop as ffi::CFRunLoopRef);
        if let Some(thread) = self.tap_thread.take() {
            let _ = thread.join();
        }
    }
}

/// Keeps a connection to the server alive and pushes queued events over it,
/// until told to stop.
fn network_loop(addr: &str, psk: &Psk, rx: &Receiver<Option<Msg>>, shared: &Shared) {
    shared.log(format!("Menghubungkan ke {addr} …"));
    loop {
        let result = session(addr, psk, rx, shared);
        let was_connected = shared.connected.swap(false, Ordering::Relaxed);
        match result {
            Ok(()) => return,
            Err(e) if was_connected => shared.log(format!("Koneksi terputus: {e}. Mencoba lagi…")),
            Err(e) => shared.log(format!(
                "Tidak bisa terhubung ke {addr}: {e}. Mencoba lagi…"
            )),
        }
        // Wait before retrying, but stop at once if asked to.
        let deadline = Instant::now() + RETRY_EVERY;
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(None) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Some(_)) => {} // events are stale while offline
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

/// One connection. `Ok` means the client is stopping.
fn session(addr: &str, psk: &Psk, rx: &Receiver<Option<Msg>>, shared: &Shared) -> io::Result<()> {
    let target = addr
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "alamat tidak ditemukan"))?;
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
    while let Ok(msg) = rx.try_recv() {
        if msg.is_none() {
            return Ok(());
        }
    }
    writer.send(&mut stream, &Msg::ReleaseAll)?;
    shared.connected.store(true, Ordering::Relaxed);
    shared.log(format!(
        "✔ Terhubung ke {addr}. Tekan Control+Option+R untuk mengontrol."
    ));

    // Ping on a fixed schedule, not only when idle: a steady stream of
    // pointer events must not starve the server's ACKs, or the watcher
    // above would declare a busy link dead.
    let mut next_ping = Instant::now() + PING_EVERY;
    loop {
        match rx.recv_timeout(next_ping.saturating_duration_since(Instant::now())) {
            Ok(Some(msg)) => writer.send(&mut stream, &msg)?,
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                let _ = writer.send(&mut stream, &Msg::ReleaseAll);
                let _ = stream.shutdown(Shutdown::Both);
                return Ok(());
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next_ping {
            writer.send(&mut stream, &Msg::Ping)?;
            next_ping = Instant::now() + PING_EVERY;
        }
    }
}
