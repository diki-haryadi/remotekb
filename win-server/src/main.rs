//! RemoteKB Windows server: accepts the Mac client and injects the keyboard,
//! mouse and scroll events it sends.

mod inject;

use std::io::{self, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use clap::Parser;
use rkb_proto::{Msg, Psk, ACK, DEFAULT_PORT};

use inject::{Backend, Injector};

/// The client pings every 2 s; this much silence means it is gone.
const IDLE_LIMIT: Duration = Duration::from_secs(6);

/// Receive keyboard and trackpad input from a Mac running rkb-mac.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Shared key; must match the one given to rkb-mac
    #[arg(long, env = "RKB_KEY", hide_env_values = true)]
    key: String,
    /// Address to listen on
    #[arg(long, default_value = "0.0.0.0")]
    bind: String,
    /// TCP port to listen on
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Print received events instead of injecting them
    #[arg(long)]
    dry_run: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    if args.key.len() < 8 {
        eprintln!("Kunci terlalu pendek: pakai minimal 8 karakter.");
        return ExitCode::FAILURE;
    }
    let psk = Psk::from_passphrase(&args.key);

    let listener = match TcpListener::bind((args.bind.as_str(), args.port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Tidak bisa membuka port {}:{}: {e}", args.bind, args.port);
            return ExitCode::FAILURE;
        }
    };
    let injector = Arc::new(Mutex::new(Injector::new(backend(args.dry_run))));

    match lan_address() {
        Some(ip) => println!("RemoteKB server siap. Di Mac jalankan:  rkb-mac {ip} --key <kunci>"),
        None => println!("RemoteKB server siap di port {}.", args.port),
    }

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
        let psk = psk.clone();
        let injector = Arc::clone(&injector);
        thread::spawn(move || {
            match serve(stream, &psk, &injector) {
                Ok(()) => println!("{peer}: terputus"),
                Err(e) => println!("{peer}: terputus ({e})"),
            }
            lock(&injector).release_all();
        });
    }
    ExitCode::SUCCESS
}

fn backend(dry_run: bool) -> Box<dyn Backend> {
    #[cfg(windows)]
    if !dry_run {
        return Box::new(inject::SendInputBackend);
    }
    #[cfg(not(windows))]
    if !dry_run {
        println!("Bukan Windows: event hanya dicetak (mode --dry-run).");
    }
    Box::new(inject::Printer)
}

fn lock(injector: &Mutex<Injector>) -> std::sync::MutexGuard<'_, Injector> {
    // A panic elsewhere must not stop us from releasing held keys.
    injector.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn serve(mut stream: TcpStream, psk: &Psk, injector: &Mutex<Injector>) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut reader = rkb_proto::server_handshake(&mut stream, psk)?;
    stream.set_read_timeout(Some(IDLE_LIMIT))?;
    println!("{}: terhubung", stream.peer_addr()?);

    loop {
        match reader.recv(&mut stream) {
            Ok(Msg::Ping) => stream.write_all(&[ACK])?,
            Ok(msg) => lock(injector).apply(msg),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

/// The address other machines on the LAN most likely reach us at. Connecting
/// a UDP socket only picks a route; no packet is sent.
fn lan_address() -> Option<std::net::IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}
