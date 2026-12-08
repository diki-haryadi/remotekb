//! The running part of the app: the server on Windows/Linux, the client on
//! macOS. Shared by the window and the tray icon, so every method takes
//! `&self` and is safe to call from any thread.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::config::Config;

const LOG_LINES: usize = 200;

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The newest log lines, with a timestamp.
#[derive(Default)]
pub struct Log(Mutex<VecDeque<String>>);

impl Log {
    pub fn push(&self, line: impl AsRef<str>) {
        let local = local_clock();
        let mut lines = lock(&self.0);
        if lines.len() == LOG_LINES {
            lines.pop_front();
        }
        let line = format!("{local}  {}", line.as_ref());
        eprintln!("{line}");
        lines.push_back(line);
    }

    pub fn lines(&self) -> Vec<String> {
        lock(&self.0).iter().cloned().collect()
    }
}

/// The local wall-clock time as `HH:MM:SS`.
#[cfg(unix)]
fn local_clock() -> String {
    // SAFETY: localtime_r only writes the `tm` we hand it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

/// The local wall-clock time as `HH:MM:SS`.
#[cfg(windows)]
fn local_clock() -> String {
    // SAFETY: GetLocalTime only fills the struct it is given.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// How things are going, in one word; picks the tray icon color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Stopped,
    Waiting,
    Connected,
    Controlling,
}

/// What the tray shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayState {
    pub level: Level,
    pub status: String,
    pub running: bool,
}

/// Common to both roles.
pub struct Core {
    pub config: Mutex<Config>,
    pub log: Arc<Log>,
    pub last_error: Mutex<Option<String>>,
}

impl Core {
    fn new(config: Config) -> Self {
        Core {
            config: Mutex::new(config),
            log: Arc::new(Log::default()),
            last_error: Mutex::new(None),
        }
    }

    pub fn config(&self) -> Config {
        lock(&self.config).clone()
    }

    /// Changes the config and saves it.
    pub fn set_config(&self, config: Config) {
        if let Err(e) = config.save() {
            self.log.push(format!("Gagal menyimpan pengaturan: {e}"));
        }
        *lock(&self.config) = config;
    }

    fn fail(&self, message: String) {
        self.log.push(format!("✖ {message}"));
        *lock(&self.last_error) = Some(message);
    }
}

#[cfg(not(target_os = "macos"))]
pub use server::Service;

#[cfg(not(target_os = "macos"))]
mod server {
    use std::net::SocketAddr;

    use rkb_server::{lan_address, Server, ServerConfig, ServerEvent};

    use super::*;

    pub struct Service {
        pub core: Core,
        server: Mutex<Option<Server>>,
    }

    impl Service {
        pub fn new(config: Config) -> Arc<Self> {
            Arc::new(Service {
                core: Core::new(config),
                server: Mutex::new(None),
            })
        }

        pub fn is_running(&self) -> bool {
            lock(&self.server).is_some()
        }

        pub fn start(&self) {
            let mut server = lock(&self.server);
            if server.is_some() {
                return;
            }
            let config = self.core.config();
            let server_config = ServerConfig {
                key: config.key,
                bind: "0.0.0.0".into(),
                port: config.port,
                dry_run: false,
            };
            let log = Arc::clone(&self.core.log);
            match Server::start(&server_config, move |event| log.push(describe(&event))) {
                Ok(started) => {
                    *lock(&self.core.last_error) = None;
                    *server = Some(started);
                }
                Err(e) => self.core.fail(e.to_string()),
            }
        }

        pub fn stop(&self) {
            if lock(&self.server).take().is_some() {
                self.core.log.push("Server dihentikan");
            }
        }

        pub fn toggle(&self) {
            if self.is_running() {
                self.stop();
            } else {
                self.start();
            }
        }

        pub fn clients(&self) -> Vec<SocketAddr> {
            lock(&self.server)
                .as_ref()
                .map(Server::clients)
                .unwrap_or_default()
        }

        /// `ip:port` the Mac should connect to.
        pub fn address(&self) -> String {
            let port = self.core.config().port;
            match lan_address() {
                Some(ip) => format!("{ip}:{port}"),
                None => format!("<ip komputer ini>:{port}"),
            }
        }

        pub fn tray_state(&self) -> TrayState {
            if !self.is_running() {
                return TrayState {
                    level: Level::Stopped,
                    status: "Server berhenti".into(),
                    running: false,
                };
            }
            let clients = self.clients();
            match clients.first() {
                None => TrayState {
                    level: Level::Waiting,
                    status: "Menunggu Mac terhubung".into(),
                    running: true,
                },
                Some(peer) => TrayState {
                    level: Level::Connected,
                    status: format!("Dikontrol dari {}", peer.ip()),
                    running: true,
                },
            }
        }
    }

    fn describe(event: &ServerEvent) -> String {
        match event {
            ServerEvent::Listening(addr) => format!("Server aktif di port {}", addr.port()),
            ServerEvent::ClientConnected(peer) => format!("✔ {} terhubung", peer.ip()),
            ServerEvent::ClientDisconnected { peer, reason: None } => {
                format!("{} terputus", peer.ip())
            }
            ServerEvent::ClientDisconnected {
                peer,
                reason: Some(r),
            } => format!("{} terputus: {r}", peer.ip()),
        }
    }
}

#[cfg(target_os = "macos")]
pub use client::Service;

#[cfg(target_os = "macos")]
mod client {
    use rkb_mac::{Client, ClientConfig, LinkState, Settings};

    use super::*;

    pub struct Service {
        pub core: Core,
        client: Mutex<Option<Client>>,
    }

    pub fn settings_of(config: &Config) -> Settings {
        Settings {
            speed: config.speed,
            scroll: config.scroll,
            invert_scroll: config.invert_scroll,
            mac_shortcuts: config.mac_shortcuts,
        }
    }

    impl Service {
        pub fn new(config: Config) -> Arc<Self> {
            Arc::new(Service {
                core: Core::new(config),
                client: Mutex::new(None),
            })
        }

        pub fn is_running(&self) -> bool {
            lock(&self.client).is_some()
        }

        pub fn start(&self) {
            let mut client = lock(&self.client);
            if client.is_some() {
                return;
            }
            let config = self.core.config();
            if config.host.trim().is_empty() || config.key.len() < 8 {
                self.core
                    .fail("Isi alamat komputer tujuan dan kunci (min. 8 karakter) dulu".into());
                return;
            }
            let yes_no = |ok: bool| if ok { "ya" } else { "TIDAK" };
            self.core.log.push(format!(
                "Izin: Accessibility {}, Input Monitoring {}",
                yes_no(rkb_mac::permissions::accessibility()),
                yes_no(rkb_mac::permissions::input_monitoring()),
            ));
            let log = Arc::clone(&self.core.log);
            let client_config = ClientConfig {
                host: config.host.clone(),
                key: config.key.clone(),
            };
            match Client::start(&client_config, settings_of(&config), move |line| {
                log.push(line)
            }) {
                Ok(started) => {
                    *lock(&self.core.last_error) = None;
                    *client = Some(started);
                }
                Err(e) => self.core.fail(e.to_string()),
            }
        }

        pub fn stop(&self) {
            // Dropping the client releases the cursor and disconnects.
            if lock(&self.client).take().is_some() {
                self.core.log.push("Koneksi diputus");
            }
        }

        pub fn toggle(&self) {
            if self.is_running() {
                self.stop();
            } else {
                self.start();
            }
        }

        pub fn state(&self) -> Option<LinkState> {
            lock(&self.client).as_ref().map(Client::state)
        }

        pub fn set_remote(&self, on: bool) {
            if let Some(client) = lock(&self.client).as_ref() {
                client.set_remote(on);
            }
        }

        pub fn toggle_remote(&self) {
            let on = self.state() != Some(LinkState::Controlling);
            self.set_remote(on);
        }

        /// Pushes speed/scroll/modifier changes to the running client.
        pub fn apply_settings(&self) {
            if let Some(client) = lock(&self.client).as_ref() {
                client.set_settings(settings_of(&self.core.config()));
            }
        }

        pub fn tray_state(&self) -> TrayState {
            let host = self.core.config().host;
            match self.state() {
                None => TrayState {
                    level: Level::Stopped,
                    status: "Tidak tersambung".into(),
                    running: false,
                },
                Some(LinkState::Connecting) => TrayState {
                    level: Level::Waiting,
                    status: format!("Menghubungkan ke {host}…"),
                    running: true,
                },
                Some(LinkState::Connected) => TrayState {
                    level: Level::Connected,
                    status: format!("Terhubung ke {host}"),
                    running: true,
                },
                Some(LinkState::Controlling) => TrayState {
                    level: Level::Controlling,
                    status: format!("Mengontrol {host}"),
                    running: true,
                },
            }
        }
    }
}
