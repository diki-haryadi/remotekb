//! RemoteKB desktop app: a settings window plus a tray icon.
//!
//! - Windows and Linux: runs the server, so the Mac can control this PC.
//! - macOS: runs the client, so this Mac's keyboard and trackpad control
//!   another computer.
//!
//! `--hidden` starts in the tray without opening the window.

// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod autostart;
mod config;
#[cfg(target_os = "macos")]
mod macos;
mod service;
mod shell;
mod tray;
mod ui;

use std::sync::mpsc;
use std::sync::Arc;

use eframe::egui;

use config::Config;
use service::{Level, Service};
use shell::{Command, Shell};

fn main() -> eframe::Result {
    let hidden = std::env::args().any(|a| a == "--hidden");
    let service = Service::new(Config::load());
    service
        .core
        .log
        .push(format!("RemoteKB {} dimulai", env!("CARGO_PKG_VERSION")));
    if service.core.config().run_on_launch {
        service.start();
    }
    let (main_tx, main_rx) = mpsc::channel();
    let shell = Shell::new(service, main_tx);
    run(shell, main_rx, hidden)
}

fn options() -> eframe::NativeOptions {
    let icon = egui::IconData {
        rgba: tray::icon_rgba(Level::Connected, 64),
        width: 64,
        height: 64,
    };
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RemoteKB")
            .with_inner_size([460.0, 680.0])
            .with_min_inner_size([380.0, 420.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    }
}

/// macOS: one window for the life of the app; closing it hides the app,
/// and the menu-bar icon brings it back.
#[cfg(target_os = "macos")]
fn run(shell: Arc<Shell>, _main_rx: mpsc::Receiver<Command>, hidden: bool) -> eframe::Result {
    eframe::run_native(
        "RemoteKB",
        options(),
        Box::new(move |cc| {
            tray::install(Arc::clone(&shell));
            if hidden && shell.has_tray() {
                macos::hide_app();
            }
            Ok(Box::new(ui::GuiApp::new(cc, shell)))
        }),
    )
}

/// Windows and Linux: the tray runs on its own threads, so the window can
/// really close; the main thread then waits for the tray to ask for it again.
#[cfg(not(target_os = "macos"))]
fn run(shell: Arc<Shell>, main_rx: mpsc::Receiver<Command>, hidden: bool) -> eframe::Result {
    tray::spawn(Arc::clone(&shell));
    let mut open = !hidden;
    loop {
        if open {
            let window_shell = Arc::clone(&shell);
            eframe::run_native(
                "RemoteKB",
                options(),
                Box::new(move |cc| Ok(Box::new(ui::GuiApp::new(cc, window_shell)))),
            )?;
            shell.set_ctx(None);
            // Without a tray, closing the window is the only way out.
            if shell.is_quitting() || !shell.has_tray() {
                break;
            }
        }
        match main_rx.recv() {
            Ok(Command::Show) => open = true,
            Ok(Command::Quit) | Err(_) => break,
            Ok(other) => {
                shell.handle(other);
                open = false;
            }
        }
    }
    shell.service.stop();
    Ok(())
}
