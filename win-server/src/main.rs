//! RemoteKB Windows server: accepts the Mac client and injects the keyboard,
//! mouse and scroll events it sends.

mod inject;

use std::io::{self, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rkb_proto::{Msg, Psk, ACK, DEFAULT_PORT};

use inject::{Backend, Injector};

/// The client pings every 2 s; this much silence means it is gone.
const IDLE_LIMIT: Duration = Duration::from_secs(6);

const USAGE: &str = "\
Receive keyboard and trackpad input from a Mac running rkb-mac.

Usage: rkb-server --key <KEY> [--bind <ADDR>] [--port <PORT>] [--dry-run]

Options:
  --key <KEY>     Shared key; must match the one given to rkb-mac [env: RKB_KEY]
  --bind <ADDR>   Address to listen on [default: 0.0.0.0]
  --port <PORT>   TCP port to listen on [default: 24850]
  --dry-run       Print received events instead of injecting them
  -h, --help      Print help
  -V, --version   Print version";

/// Command-line options. Parsed by hand: clap would pull in a newer
/// windows-sys that needs `dlltool` to build with the windows-gnu toolchain.
struct Args {
    key: String,
    bind: String,
    port: u16,
    dry_run: bool,
}

impl Args {
    fn parse(mut argv: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut args = Args {
            key: std::env::var("RKB_KEY").unwrap_or_default(),
            bind: "0.0.0.0".to_owned(),
            port: DEFAULT_PORT,
            dry_run: false,
        };
        while let Some(flag) = argv.next() {
            let (name, inline) = match flag.split_once('=') {
                Some((n, v)) => (n.to_owned(), Some(v.to_owned())),
                None => (flag, None),
            };
            let mut value = || inline.clone().or_else(|| argv.next()).ok_or(format!("{name} needs a value"));
            match name.as_str() {
                "--key" => args.key = value()?,
                "--bind" => args.bind = value()?,
                "--port" => args.port = value()?.parse().map_err(|_| "--port must be a number 1-65535")?,
                "--dry-run" => args.dry_run = true,
                "-h" | "--help" => return Err(USAGE.to_owned()),
                "-V" | "--version" => return Err(format!("rkb-server {}", env!("CARGO_PKG_VERSION"))),
                other => return Err(format!("unknown option '{other}'\n\n{USAGE}")),
            }
        }
        if args.key.is_empty() {
            return Err(format!("--key is required\n\n{USAGE}"));
        }
        Ok(args)
    }
}

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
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
