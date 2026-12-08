//! RemoteKB server core: accepts the Mac client and injects the keyboard,
//! mouse and scroll events it sends. Used by the `rkb-server` CLI and by the
//! desktop app on Windows and Linux.

pub mod inject;

use std::io::{self, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rkb_proto::{Msg, Psk, ACK};

use inject::{Backend, Injector};

/// The client pings every 2 s; this much silence means it is gone.
const IDLE_LIMIT: Duration = Duration::from_secs(6);
/// How often the accept loop checks whether it should stop.
const ACCEPT_POLL: Duration = Duration::from_millis(100);

/// What the server should do.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub key: String,
    pub bind: String,
    pub port: u16,
    /// Print events instead of injecting them.
    pub dry_run: bool,
}

/// Something that happened, for logs and status displays.
#[derive(Debug, Clone)]
pub enum ServerEvent {
    Listening(SocketAddr),
    ClientConnected(SocketAddr),
    ClientDisconnected {
        peer: SocketAddr,
        reason: Option<String>,
    },
}

/// A running server. Dropping it stops the server.
pub struct Server {
    stop: Arc<AtomicBool>,
    clients: Arc<Mutex<Vec<(SocketAddr, TcpStream)>>>,
    accept_thread: Option<JoinHandle<()>>,
    local_addr: SocketAddr,
}

/// Why the server could not start.
#[derive(Debug)]
pub enum StartError {
    KeyTooShort,
    Bind(io::Error),
    Backend(io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::KeyTooShort => write!(f, "kunci terlalu pendek: pakai minimal 8 karakter"),
            StartError::Bind(e) => write!(f, "tidak bisa membuka port: {e}"),
            StartError::Backend(e) => write!(f, "tidak bisa menyiapkan input virtual: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

impl Server {
    /// Binds the port and starts accepting clients in the background.
    /// `on_event` is called from background threads.
    pub fn start(
        config: &ServerConfig,
        on_event: impl Fn(ServerEvent) + Send + Sync + 'static,
    ) -> Result<Server, StartError> {
        if config.key.len() < 8 {
            return Err(StartError::KeyTooShort);
        }
        let backend = backend(config.dry_run).map_err(StartError::Backend)?;
        let listener =
            TcpListener::bind((config.bind.as_str(), config.port)).map_err(StartError::Bind)?;
        listener.set_nonblocking(true).map_err(StartError::Bind)?;
        let local_addr = listener.local_addr().map_err(StartError::Bind)?;

        let stop = Arc::new(AtomicBool::new(false));
        let clients = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::new(Shared {
            psk: Psk::from_passphrase(&config.key),
            injector: Mutex::new(Injector::new(backend)),
            clients: Arc::clone(&clients),
            on_event: Box::new(on_event),
        });
        (shared.on_event)(ServerEvent::Listening(local_addr));

        let accept_thread = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || accept_loop(&listener, &stop, &shared))
        };
        Ok(Server {
            stop,
            clients,
            accept_thread: Some(accept_thread),
            local_addr,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Addresses of the clients connected right now.
    pub fn clients(&self) -> Vec<SocketAddr> {
        lock(&self.clients).iter().map(|(addr, _)| *addr).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for (_, stream) in lock(&self.clients).iter() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if let Some(thread) = self.accept_thread.take() {
            let _ = thread.join();
        }
    }
}

struct Shared {
    psk: Psk,
    injector: Mutex<Injector>,
    clients: Arc<Mutex<Vec<(SocketAddr, TcpStream)>>>,
    on_event: Box<dyn Fn(ServerEvent) + Send + Sync>,
}

fn backend(dry_run: bool) -> io::Result<Box<dyn Backend>> {
    if dry_run {
        return Ok(Box::new(inject::Printer));
    }
    #[cfg(windows)]
    return Ok(Box::new(inject::SendInputBackend));
    #[cfg(target_os = "linux")]
    return Ok(Box::new(inject::UinputBackend::new()?));
    #[cfg(not(any(windows, target_os = "linux")))]
    return Ok(Box::new(inject::Printer));
}

/// Locks a mutex even if a panic poisoned it: releasing held keys matters
/// more than the panic.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn accept_loop(listener: &TcpListener, stop: &AtomicBool, shared: &Arc<Shared>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                let shared = Arc::clone(shared);
                thread::spawn(move || {
                    let reason = serve(stream, peer, &shared).err();
                    lock(&shared.clients).retain(|(addr, _)| *addr != peer);
                    lock(&shared.injector).release_all();
                    (shared.on_event)(ServerEvent::ClientDisconnected { peer, reason });
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(ACCEPT_POLL),
            Err(_) => thread::sleep(ACCEPT_POLL),
        }
    }
}

/// Serves one client until it leaves; the error says why it was dropped.
fn serve(mut stream: TcpStream, peer: SocketAddr, shared: &Shared) -> Result<(), String> {
    let setup = |stream: &mut TcpStream| -> io::Result<_> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        let reader = rkb_proto::server_handshake(stream, &shared.psk)?;
        stream.set_read_timeout(Some(IDLE_LIMIT))?;
        Ok(reader)
    };
    let mut reader = setup(&mut stream).map_err(|e| format!("handshake: {e}"))?;

    if let Ok(clone) = stream.try_clone() {
        lock(&shared.clients).push((peer, clone));
    }
    (shared.on_event)(ServerEvent::ClientConnected(peer));

    loop {
        match reader.recv(&mut stream) {
            Ok(Msg::Ping) => stream.write_all(&[ACK]).map_err(|e| e.to_string())?,
            Ok(msg) => lock(&shared.injector).apply(msg),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The address other machines on the LAN most likely reach us at. Connecting
/// a UDP socket only picks a route; no packet is sent.
pub fn lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn start_serve_and_stop() {
        let config = ServerConfig {
            key: "kunci-tes-123".into(),
            bind: "127.0.0.1".into(),
            port: 0,
            dry_run: true,
        };
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let server = Server::start(&config, move |e| {
            let _ = lock(&tx).send(e);
        })
        .unwrap();
        assert!(matches!(rx.recv().unwrap(), ServerEvent::Listening(_)));

        let mut stream = TcpStream::connect(server.local_addr()).unwrap();
        let mut writer =
            rkb_proto::client_handshake(&mut stream, &Psk::from_passphrase("kunci-tes-123"))
                .unwrap();
        assert!(matches!(
            rx.recv().unwrap(),
            ServerEvent::ClientConnected(_)
        ));
        assert_eq!(server.clients().len(), 1);

        writer.send(&mut stream, &Msg::Ping).unwrap();
        let mut ack = [0u8; 1];
        io::Read::read_exact(&mut stream, &mut ack).unwrap();
        assert_eq!(ack[0], ACK);

        drop(server);
        assert!(matches!(
            rx.recv().unwrap(),
            ServerEvent::ClientDisconnected { .. }
        ));
    }

    #[test]
    fn wrong_key_reports_reason() {
        let config = ServerConfig {
            key: "kunci-tes-123".into(),
            bind: "127.0.0.1".into(),
            port: 0,
            dry_run: true,
        };
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let server = Server::start(&config, move |e| {
            let _ = lock(&tx).send(e);
        })
        .unwrap();
        rx.recv().unwrap();
        let mut stream = TcpStream::connect(server.local_addr()).unwrap();
        assert!(
            rkb_proto::client_handshake(&mut stream, &Psk::from_passphrase("salah-salah")).is_err()
        );
        match rx.recv().unwrap() {
            ServerEvent::ClientDisconnected {
                reason: Some(r), ..
            } => assert!(r.contains("authentication")),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn short_key_is_refused() {
        let config = ServerConfig {
            key: "pendek".into(),
            bind: "127.0.0.1".into(),
            port: 0,
            dry_run: true,
        };
        assert!(matches!(
            Server::start(&config, |_| {}),
            Err(StartError::KeyTooShort)
        ));
    }
}
