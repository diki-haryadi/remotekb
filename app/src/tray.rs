//! The tray icon (menu bar extra on macOS) and its menu.
//!
//! - Windows: `tray-icon` on a thread of its own with a Win32 message pump,
//!   so it keeps working while no window is open.
//! - macOS: `tray-icon` on the main thread (AppKit requires it), refreshed
//!   by a run-loop timer so it stays current while the window is hidden.
//! - Linux: `ksni` (StatusNotifierItem over D-Bus): KDE, XFCE, Cinnamon,
//!   and GNOME with the AppIndicator extension.

use crate::service::{Level, TrayState};
use crate::shell::Command;

/// RGBA pixels of the icon for a given state.
pub fn icon_rgba(level: Level, size: u32) -> Vec<u8> {
    let (r, g, b) = match level {
        Level::Stopped => (128, 128, 128),
        Level::Waiting => (230, 160, 30),
        Level::Connected => (40, 170, 90),
        Level::Controlling => (45, 120, 230),
    };
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let radius = s * 0.22;
    let (lo, hi) = (s * 0.06, s * 0.94);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square background.
            let cx = fx.clamp(lo + radius, hi - radius);
            let cy = fy.clamp(lo + radius, hi - radius);
            let inside = (fx - cx).powi(2) + (fy - cy).powi(2) <= radius * radius
                && fx >= lo
                && fx <= hi
                && fy >= lo
                && fy <= hi;
            if !inside {
                continue;
            }
            // White keyboard: three rows of keys and a space bar.
            let (u, v) = (fx / s, fy / s);
            let key_row = [(0.28, 0.38), (0.43, 0.53)]
                .iter()
                .any(|&(a, b)| v >= a && v < b);
            let key_col = ((u - 0.2) / 0.15).fract() < 0.66 && (0.2..0.8).contains(&u);
            let space = (0.6..0.7).contains(&v) && (0.3..0.7).contains(&u);
            let white = (key_row && key_col) || space;
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&if white {
                [255, 255, 255, 255]
            } else {
                [r, g, b, 255]
            });
        }
    }
    px
}

/// Menu labels for a state; shared by the backends.
struct Labels {
    toggle: &'static str,
    /// macOS only: the "control the other computer" item.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    remote: Option<&'static str>,
}

fn labels(state: &TrayState) -> Labels {
    let toggle = match (cfg!(target_os = "macos"), state.running) {
        (true, true) => "Putuskan",
        (true, false) => "Sambungkan",
        (false, true) => "Hentikan server",
        (false, false) => "Mulai server",
    };
    let remote = cfg!(target_os = "macos").then_some(if state.level == Level::Controlling {
        "Kembali ke Mac  (⌃⌥R)"
    } else {
        "Kontrol komputer lain  (⌃⌥R)"
    });
    Labels { toggle, remote }
}

#[cfg(any(windows, target_os = "macos"))]
fn command_for(id: &str) -> Option<Command> {
    Some(match id {
        "show" => Command::Show,
        "toggle" => Command::ToggleService,
        "remote" => Command::ToggleRemote,
        "quit" => Command::Quit,
        _ => return None,
    })
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::sync::Arc;

    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use super::*;
    use crate::shell::Shell;

    /// A `tray-icon` tray. Must be used on the thread that created it.
    pub struct NativeTray {
        icon: TrayIcon,
        status: MenuItem,
        toggle: MenuItem,
        remote: Option<MenuItem>,
        last: Option<TrayState>,
    }

    fn icon(level: Level) -> Icon {
        Icon::from_rgba(icon_rgba(level, 64), 64, 64).expect("icon size matches its pixels")
    }

    impl NativeTray {
        pub fn new(shell: &Arc<Shell>) -> Result<Self, String> {
            let state = shell.service.tray_state();
            let labels = labels(&state);
            let status = MenuItem::with_id("status", &state.status, false, None);
            let show = MenuItem::with_id("show", "Buka RemoteKB…", true, None);
            let toggle = MenuItem::with_id("toggle", labels.toggle, true, None);
            let remote = labels
                .remote
                .map(|text| MenuItem::with_id("remote", text, state.running, None));
            let quit = MenuItem::with_id("quit", "Keluar", true, None);

            let menu = Menu::new();
            let separator = PredefinedMenuItem::separator();
            let separator2 = PredefinedMenuItem::separator();
            menu.append_items(&[&status, &separator, &show, &toggle])
                .map_err(|e| e.to_string())?;
            if let Some(remote) = &remote {
                menu.append(remote).map_err(|e| e.to_string())?;
            }
            menu.append_items(&[&separator2, &quit])
                .map_err(|e| e.to_string())?;

            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(cfg!(target_os = "macos"))
                .with_tooltip(format!("RemoteKB — {}", state.status))
                .with_icon(icon(state.level))
                .build()
                .map_err(|e| e.to_string())?;

            let menu_shell = Arc::clone(shell);
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                if let Some(command) = command_for(&event.id.0) {
                    menu_shell.handle(command);
                }
            }));
            let click_shell = Arc::clone(shell);
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    if !cfg!(target_os = "macos") {
                        click_shell.handle(Command::Show);
                    }
                }
            }));

            Ok(NativeTray {
                icon,
                status,
                toggle,
                remote,
                last: Some(state),
            })
        }

        pub fn update(&mut self, state: TrayState) {
            if self.last.as_ref() == Some(&state) {
                return;
            }
            let labels = labels(&state);
            self.status.set_text(&state.status);
            self.toggle.set_text(labels.toggle);
            if let (Some(item), Some(text)) = (&self.remote, labels.remote) {
                item.set_text(text);
                item.set_enabled(state.running);
            }
            if self.last.as_ref().map(|s| s.level) != Some(state.level) {
                let _ = self.icon.set_icon(Some(icon(state.level)));
            }
            let _ = self
                .icon
                .set_tooltip(Some(format!("RemoteKB — {}", state.status)));
            self.last = Some(state);
        }
    }
}

/// Windows: runs the tray on its own thread for the life of the process.
#[cfg(windows)]
pub fn spawn(shell: std::sync::Arc<crate::shell::Shell>) {
    use std::time::Duration;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    std::thread::spawn(move || {
        let mut tray = match native::NativeTray::new(&shell) {
            Ok(tray) => tray,
            Err(e) => {
                shell.tray_failed(&e);
                return;
            }
        };
        while !shell.is_quitting() {
            // SAFETY: standard Win32 message pump for this thread's windows.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            tray.update(shell.service.tray_state());
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

/// macOS: creates the tray on the main thread (call from inside the running
/// app) and refreshes it twice a second with a run-loop timer.
#[cfg(target_os = "macos")]
pub fn install(shell: std::sync::Arc<crate::shell::Shell>) {
    use std::cell::RefCell;
    use std::ffi::c_void;

    thread_local! {
        static TRAY: RefCell<Option<(native::NativeTray, std::sync::Arc<crate::shell::Shell>)>> =
            const { RefCell::new(None) };
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFAbsoluteTimeGetCurrent() -> f64;
        fn CFRunLoopGetMain() -> *mut c_void;
        fn CFRunLoopTimerCreate(
            alloc: *const c_void,
            fire_date: f64,
            interval: f64,
            flags: usize,
            order: isize,
            callout: extern "C" fn(*mut c_void, *mut c_void),
            context: *mut c_void,
        ) -> *mut c_void;
        fn CFRunLoopAddTimer(rl: *mut c_void, timer: *mut c_void, mode: *const c_void);
    }

    extern "C" fn tick(_timer: *mut c_void, _info: *mut c_void) {
        TRAY.with(|slot| {
            if let Some((tray, shell)) = slot.borrow_mut().as_mut() {
                tray.update(shell.service.tray_state());
            }
        });
    }

    match native::NativeTray::new(&shell) {
        Ok(tray) => {
            TRAY.with(|slot| *slot.borrow_mut() = Some((tray, shell)));
            // SAFETY: a repeating timer on the main run loop; it lives for
            // the rest of the process.
            unsafe {
                let timer = CFRunLoopTimerCreate(
                    std::ptr::null(),
                    CFAbsoluteTimeGetCurrent() + 0.5,
                    0.5,
                    0,
                    0,
                    tick,
                    std::ptr::null_mut(),
                );
                CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
            }
        }
        Err(e) => shell.tray_failed(&e),
    }
}

/// Linux: a StatusNotifierItem served over D-Bus from background threads.
#[cfg(target_os = "linux")]
pub fn spawn(shell: std::sync::Arc<crate::shell::Shell>) {
    use std::sync::Arc;
    use std::time::Duration;

    use ksni::blocking::TrayMethods;
    use ksni::menu::{MenuItem, StandardItem};

    struct SniTray {
        shell: Arc<crate::shell::Shell>,
        state: TrayState,
    }

    fn item(label: &str, enabled: bool, command: Option<Command>) -> MenuItem<SniTray> {
        StandardItem {
            label: label.to_owned(),
            enabled,
            activate: Box::new(move |tray: &mut SniTray| {
                if let Some(command) = command {
                    tray.shell.handle(command);
                }
            }),
            ..Default::default()
        }
        .into()
    }

    impl ksni::Tray for SniTray {
        fn id(&self) -> String {
            "remotekb".into()
        }
        fn title(&self) -> String {
            "RemoteKB".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // ksni wants ARGB in network byte order.
            let rgba = icon_rgba(self.state.level, 32);
            let (pixels, _) = rgba.as_chunks::<4>();
            let data = pixels
                .iter()
                .flat_map(|&[r, g, b, a]| [a, r, g, b])
                .collect();
            vec![ksni::Icon {
                width: 32,
                height: 32,
                data,
            }]
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "RemoteKB".into(),
                description: self.state.status.clone(),
                ..Default::default()
            }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            self.shell.handle(Command::Show);
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            let labels = labels(&self.state);
            vec![
                item(&self.state.status, false, None),
                MenuItem::Separator,
                item("Buka RemoteKB…", true, Some(Command::Show)),
                item(labels.toggle, true, Some(Command::ToggleService)),
                MenuItem::Separator,
                item("Keluar", true, Some(Command::Quit)),
            ]
        }
    }

    std::thread::spawn(move || {
        let state = shell.service.tray_state();
        let handle = match (SniTray {
            shell: Arc::clone(&shell),
            state: state.clone(),
        })
        .spawn()
        {
            Ok(handle) => handle,
            Err(e) => {
                shell.tray_failed(&e.to_string());
                return;
            }
        };
        let mut last = state;
        while !shell.is_quitting() {
            std::thread::sleep(Duration::from_millis(500));
            let state = shell.service.tray_state();
            if state != last {
                last = state.clone();
                handle.update(|tray| tray.state = state);
            }
        }
        handle.shutdown().wait();
    });
}
