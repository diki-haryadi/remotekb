//! The settings window.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};

use crate::autostart;
use crate::config::{random_key, Config};
use crate::service::Level;
use crate::shell::Shell;

pub struct GuiApp {
    shell: Arc<Shell>,
    /// The config as edited in the window; saved when it changes.
    draft: Config,
    show_key: bool,
    autostart: bool,
    notice: Option<String>,
}

impl GuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>, shell: Arc<Shell>) -> Self {
        shell.set_ctx(Some(cc.egui_ctx.clone()));
        let draft = shell.service.core.config();
        GuiApp {
            shell,
            draft,
            show_key: false,
            autostart: autostart::is_enabled(),
            notice: None,
        }
    }

    /// Saves the draft if it changed. Returns whether the connection-level
    /// settings (key, port, host) changed, which need a restart.
    fn commit(&mut self) -> bool {
        let saved = self.shell.service.core.config();
        if saved == self.draft {
            return false;
        }
        let restart = saved.key != self.draft.key
            || saved.port != self.draft.port
            || saved.host != self.draft.host;
        self.shell.service.core.set_config(self.draft.clone());
        restart
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested())
            && self.shell.has_tray()
            && !self.shell.is_quitting()
        {
            // On macOS keep the app (and its tray) alive and just hide.
            #[cfg(target_os = "macos")]
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                crate::macos::hide_app();
            }
        }

        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .default_height(150.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("Log").strong());
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for line in self.shell.service.core.log.lines() {
                            ui.label(RichText::new(line).monospace().size(11.0));
                        }
                    });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.header(ui);
                ui.add_space(8.0);
                self.role_panel(ui);
                ui.add_space(8.0);
                self.general(ui);
            });
        });

        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Stopped => Color32::GRAY,
        Level::Waiting => Color32::from_rgb(230, 160, 30),
        Level::Connected => Color32::from_rgb(40, 170, 90),
        Level::Controlling => Color32::from_rgb(45, 120, 230),
    }
}

impl GuiApp {
    fn header(&mut self, ui: &mut egui::Ui) {
        let state = self.shell.service.tray_state();
        ui.horizontal(|ui| {
            ui.heading(if cfg!(target_os = "macos") {
                "RemoteKB · Mac"
            } else {
                "RemoteKB · Server"
            });
        });
        ui.horizontal(|ui| {
            // A painted dot: egui's built-in font has no "●".
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 6.0, level_color(state.level));
            ui.label(RichText::new(&state.status).strong());
        });
        if let Some(error) = self
            .shell
            .service
            .core
            .last_error
            .lock()
            .ok()
            .and_then(|e| e.clone())
        {
            ui.colored_label(Color32::from_rgb(220, 70, 60), error);
        }
    }

    fn key_editor(&mut self, ui: &mut egui::Ui, can_generate: bool) {
        ui.label("Kunci bersama");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.draft.key)
                    .password(!self.show_key)
                    .desired_width(200.0),
            );
            if ui
                .button(if self.show_key {
                    "Sembunyikan"
                } else {
                    "Lihat"
                })
                .clicked()
            {
                self.show_key = !self.show_key;
            }
            if ui.button("Salin").clicked() {
                ui.ctx().copy_text(self.draft.key.clone());
                self.notice = Some("Kunci disalin".into());
            }
            if can_generate && ui.button("Acak baru").clicked() {
                self.draft.key = random_key();
                self.show_key = true;
            }
        });
        if self.draft.key.len() < 8 {
            ui.colored_label(Color32::from_rgb(220, 70, 60), "Minimal 8 karakter.");
        }
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Umum")
            .default_open(true)
            .show(ui, |ui| {
                let run_label = if cfg!(target_os = "macos") {
                    "Sambungkan otomatis saat aplikasi dibuka"
                } else {
                    "Jalankan server otomatis saat aplikasi dibuka"
                };
                ui.checkbox(&mut self.draft.run_on_launch, run_label);
                let mut autostart = self.autostart;
                if ui
                    .checkbox(&mut autostart, "Buka saat login (tersembunyi di tray)")
                    .changed()
                {
                    match autostart::set(autostart) {
                        Ok(()) => {
                            self.autostart = autostart;
                            self.notice = None;
                        }
                        Err(e) => self.notice = Some(format!("Gagal mengubah autostart: {e}")),
                    }
                }
                ui.label(
                    RichText::new(format!("Pengaturan: {}", Config::path().display()))
                        .small()
                        .weak(),
                );
                if let Some(notice) = &self.notice {
                    ui.label(RichText::new(notice).italics());
                }
            });
        if self.commit() {
            // Key/port/host only take effect on the next start.
            self.notice = Some("Klik Terapkan agar perubahan koneksi berlaku.".into());
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl GuiApp {
    fn role_panel(&mut self, ui: &mut egui::Ui) {
        let service = Arc::clone(&self.shell.service);
        let running = service.is_running();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Di Mac, sambungkan ke alamat ini:");
            ui.horizontal(|ui| {
                let address = service.address();
                ui.label(RichText::new(&address).monospace().size(16.0).strong());
                if ui.button("Salin").clicked() {
                    ui.ctx().copy_text(address);
                }
            });
            let clients = service.clients();
            if !clients.is_empty() {
                let list: Vec<String> = clients.iter().map(|c| c.ip().to_string()).collect();
                ui.label(format!("Terhubung: {}", list.join(", ")));
            }
            ui.add_space(6.0);
            let label = if running {
                "Hentikan server"
            } else {
                "▶ Mulai server"
            };
            if ui
                .add_sized([180.0, 30.0], egui::Button::new(label))
                .clicked()
            {
                service.toggle();
            }
        });

        ui.add_space(8.0);
        egui::CollapsingHeader::new("Koneksi").default_open(true).show(ui, |ui| {
            self.key_editor(ui, true);
            ui.horizontal(|ui| {
                ui.label("Port");
                ui.add(egui::DragValue::new(&mut self.draft.port).range(1024..=65535));
            });
            if ui.button("Terapkan (mulai ulang server)").clicked() {
                self.commit();
                service.stop();
                service.start();
                self.notice = None;
            }
            #[cfg(target_os = "linux")]
            ui.label(
                RichText::new("Linux butuh akses ke /dev/uinput: jalankan scripts/install-linux.sh sekali.")
                    .small()
                    .weak(),
            );
        });
    }
}

#[cfg(target_os = "macos")]
impl GuiApp {
    fn role_panel(&mut self, ui: &mut egui::Ui) {
        use rkb_mac::{permissions, LinkState};

        let service = Arc::clone(&self.shell.service);
        let state = service.state();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let label = if state.is_some() {
                    "Putuskan"
                } else {
                    "▶ Sambungkan"
                };
                if ui
                    .add_sized([150.0, 30.0], egui::Button::new(label))
                    .clicked()
                {
                    self.commit();
                    service.toggle();
                }
                let controlling = state == Some(LinkState::Controlling);
                let remote_label = if controlling {
                    "◀ Kembali ke Mac"
                } else {
                    "Kontrol komputer lain"
                };
                let enabled = matches!(state, Some(LinkState::Connected | LinkState::Controlling));
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(remote_label).min_size([180.0, 30.0].into()),
                    )
                    .clicked()
                {
                    service.set_remote(!controlling);
                }
            });
            ui.label(
                RichText::new("Pintasan: Control + Option + R untuk pindah kontrol.")
                    .small()
                    .weak(),
            );
        });

        ui.add_space(8.0);
        egui::CollapsingHeader::new("Koneksi")
            .default_open(true)
            .show(ui, |ui| {
                ui.label("Alamat komputer tujuan (IP atau IP:port)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.draft.host)
                        .hint_text("192.168.1.50")
                        .desired_width(260.0),
                );
                self.key_editor(ui, false);
                if ui.button("Terapkan (sambung ulang)").clicked() {
                    self.commit();
                    service.stop();
                    service.start();
                    self.notice = None;
                }
            });

        egui::CollapsingHeader::new("Input")
            .default_open(true)
            .show(ui, |ui| {
                let before = (
                    self.draft.speed,
                    self.draft.scroll,
                    self.draft.invert_scroll,
                    self.draft.mac_shortcuts,
                );
                ui.add(
                    egui::Slider::new(&mut self.draft.speed, 0.2..=4.0).text("Kecepatan kursor"),
                );
                ui.add(
                    egui::Slider::new(&mut self.draft.scroll, 0.5..=8.0).text("Kecepatan scroll"),
                );
                ui.checkbox(&mut self.draft.invert_scroll, "Balik arah scroll");
                ui.checkbox(
                    &mut self.draft.mac_shortcuts,
                    "⌘ sebagai Ctrl (⌘C/⌘V seperti di Mac)",
                );
                let after = (
                    self.draft.speed,
                    self.draft.scroll,
                    self.draft.invert_scroll,
                    self.draft.mac_shortcuts,
                );
                if before != after {
                    self.commit();
                    service.apply_settings();
                }
            });

        egui::CollapsingHeader::new("Izin macOS").default_open(!permissions::accessibility()).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, ok: bool, name: &str, request: fn(), pane: &str| {
                ui.horizontal(|ui| {
                    let (mark, color) = if ok { ("✔", Color32::from_rgb(40, 170, 90)) } else { ("✖", Color32::from_rgb(220, 70, 60)) };
                    ui.label(RichText::new(mark).color(color));
                    ui.label(name);
                    if !ok && ui.button("Minta izin").clicked() {
                        request();
                    }
                    if ui.button("Buka Pengaturan").clicked() {
                        permissions::open_settings(pane);
                    }
                });
            };
            row(ui, permissions::accessibility(), "Accessibility", permissions::request_accessibility, "Privacy_Accessibility");
            row(
                ui,
                permissions::input_monitoring(),
                "Input Monitoring",
                permissions::request_input_monitoring,
                "Privacy_ListenEvent",
            );
            if !(permissions::accessibility() && permissions::input_monitoring())
                && ui
                    .button("Buka ulang RemoteKB")
                    .on_hover_text("macOS baru membaca izin baru setelah aplikasi dibuka ulang")
                    .clicked()
            {
                crate::macos::relaunch();
            }
            ui.label(
                RichText::new(
                    "Sudah diizinkan tapi masih ✖? Buka ulang aplikasi. Jika tetap ✖, hapus RemoteKB dari daftar \
                     (tombol −) di kedua pengaturan, lalu klik \"Minta izin\" lagi.",
                )
                    .small()
                    .weak(),
            );
        });
    }
}
