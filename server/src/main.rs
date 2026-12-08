//! `rkb-server` command line: runs the RemoteKB server in a terminal.

use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use rkb_proto::DEFAULT_PORT;
use rkb_server::{lan_address, Server, ServerConfig, ServerEvent};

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
            let mut value = || {
                inline
                    .clone()
                    .or_else(|| argv.next())
                    .ok_or(format!("{name} needs a value"))
            };
            match name.as_str() {
                "--key" => args.key = value()?,
                "--bind" => args.bind = value()?,
                "--port" => {
                    args.port = value()?
                        .parse()
                        .map_err(|_| "--port must be a number 1-65535")?
                }
                "--dry-run" => args.dry_run = true,
                "-h" | "--help" => return Err(USAGE.to_owned()),
                "-V" | "--version" => {
                    return Err(format!("rkb-server {}", env!("CARGO_PKG_VERSION")))
                }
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
    let config = ServerConfig {
        key: args.key,
        bind: args.bind,
        port: args.port,
        dry_run: args.dry_run,
    };
    let _server = match Server::start(&config, print_event) {
        Ok(server) => server,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match lan_address() {
        Some(ip) => println!("RemoteKB server siap. Di Mac jalankan:  rkb-mac {ip} --key <kunci>"),
        None => println!("RemoteKB server siap di port {}.", config.port),
    }
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

fn print_event(event: ServerEvent) {
    match event {
        ServerEvent::Listening(addr) => println!("Mendengarkan di {addr}"),
        ServerEvent::ClientConnected(peer) => println!("{peer}: terhubung"),
        ServerEvent::ClientDisconnected { peer, reason: None } => println!("{peer}: terputus"),
        ServerEvent::ClientDisconnected {
            peer,
            reason: Some(r),
        } => println!("{peer}: terputus ({r})"),
    }
}
