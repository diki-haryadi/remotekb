//! Glue between the tray, the window and the service: what "show", "quit"
//! and friends mean on each platform.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::service::{lock, Service};

/// Something the user asked for from the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Show,
    ToggleService,
    /// macOS: hand control to the other computer, or take it back.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ToggleRemote,
    Quit,
}

pub struct Shell {
    pub service: Arc<Service>,
    /// The open window's egui context, if a window is open.
    ctx: Mutex<Option<eframe::egui::Context>>,
    /// Wakes the main thread when no window is open (Windows, Linux).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    main_tx: Mutex<Sender<Command>>,
    quitting: AtomicBool,
    tray_ok: AtomicBool,
}

impl Shell {
    pub fn new(service: Arc<Service>, main_tx: Sender<Command>) -> Arc<Self> {
        Arc::new(Shell {
            service,
            ctx: Mutex::new(None),
            main_tx: Mutex::new(main_tx),
            quitting: AtomicBool::new(false),
            tray_ok: AtomicBool::new(true),
        })
    }

    pub fn set_ctx(&self, ctx: Option<eframe::egui::Context>) {
        *lock(&self.ctx) = ctx;
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::Relaxed)
    }

    /// Whether a tray icon exists. Without one, closing the window quits.
    pub fn has_tray(&self) -> bool {
        self.tray_ok.load(Ordering::Relaxed)
    }

    pub fn tray_failed(&self, why: &str) {
        self.tray_ok.store(false, Ordering::Relaxed);
        self.service.core.log.push(format!(
            "Tray icon tidak tersedia ({why}); menutup jendela = keluar."
        ));
        // The window is now the only way in: make sure it is up.
        self.handle(Command::Show);
    }

    pub fn handle(&self, command: Command) {
        match command {
            Command::ToggleService => self.service.toggle(),
            Command::ToggleRemote => {
                #[cfg(target_os = "macos")]
                self.service.toggle_remote();
            }
            Command::Show => self.show(),
            Command::Quit => self.quit(),
        }
        if let Some(ctx) = lock(&self.ctx).as_ref() {
            ctx.request_repaint();
        }
    }

    #[cfg(target_os = "macos")]
    fn show(&self) {
        crate::macos::show_app();
    }

    #[cfg(target_os = "macos")]
    fn quit(&self) {
        self.quitting.store(true, Ordering::Relaxed);
        self.service.stop();
        std::process::exit(0);
    }

    #[cfg(not(target_os = "macos"))]
    fn show(&self) {
        use eframe::egui::ViewportCommand;
        match lock(&self.ctx).as_ref() {
            Some(ctx) => {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            None => {
                let _ = lock(&self.main_tx).send(Command::Show);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn quit(&self) {
        self.quitting.store(true, Ordering::Relaxed);
        if let Some(ctx) = lock(&self.ctx).as_ref() {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
        }
        let _ = lock(&self.main_tx).send(Command::Quit);
    }
}
