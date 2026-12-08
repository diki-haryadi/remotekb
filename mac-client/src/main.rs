//! `rkb-mac` command line: forwards this Mac's keyboard and trackpad to a
//! computer running the RemoteKB server. Press ⌃⌥R (Control+Option+R) to
//! switch control between the Mac and the other computer.

use std::process::ExitCode;

#[cfg(not(target_os = "macos"))]
fn main() -> ExitCode {
    eprintln!("rkb-mac hanya berjalan di macOS.");
    ExitCode::FAILURE
}

#[cfg(target_os = "macos")]
fn main() -> ExitCode {
    cli::main()
}

#[cfg(target_os = "macos")]
mod cli {
    use std::process::ExitCode;
    use std::thread;
    use std::time::Duration;

    use clap::Parser;
    use rkb_mac::{permissions, Client, ClientConfig, Settings};

    /// Use this Mac's keyboard and trackpad on another computer.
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

    pub fn main() -> ExitCode {
        let args = Args::parse();
        if !permissions::accessibility() {
            eprintln!(
                "Izin Accessibility belum diberikan untuk aplikasi terminal ini.\n\
             Buka System Settings → Privacy & Security → Accessibility (dan Input Monitoring),\n\
             aktifkan Terminal/iTerm yang menjalankan rkb-mac, lalu jalankan ulang."
            );
        }
        println!("RemoteKB (Ctrl+C untuk keluar)");

        let config = ClientConfig {
            host: args.host,
            key: args.key,
        };
        let settings = Settings {
            speed: args.speed,
            scroll: args.scroll,
            invert_scroll: args.invert_scroll,
            mac_shortcuts: !args.raw_modifiers,
        };
        let _client = match Client::start(&config, settings, |line| println!("{line}")) {
            Ok(client) => client,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }
}
