//! Turns Quartz events from the tap into protocol messages and decides which
//! events macOS still gets to see.

use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use rkb_proto::{Button, Msg};

use crate::ffi::{self, CFMachPortRef, CGEventRef};
use crate::keymap::{self, WinKey};

/// User-tunable translation settings.
pub struct Settings {
    pub speed: f64,
    pub scroll: f64,
    pub invert_scroll: bool,
    pub mac_shortcuts: bool,
}

/// State owned by the tap callback. It only ever runs on the main thread's
/// run loop, so no locking is needed.
pub struct Capture {
    settings: Settings,
    tx: Sender<Msg>,
    connected: Arc<AtomicBool>,
    pub tap: CFMachPortRef,
    remote: bool,
    move_rest: (f64, f64),
    wheel_rest: (f64, f64),
}

enum Verdict {
    Pass,
    Swallow,
}

impl Capture {
    pub fn new(settings: Settings, tx: Sender<Msg>, connected: Arc<AtomicBool>) -> Self {
        Capture {
            settings,
            tx,
            connected,
            tap: ptr::null_mut(),
            remote: false,
            move_rest: (0.0, 0.0),
            wheel_rest: (0.0, 0.0),
        }
    }

    fn send(&self, msg: Msg) {
        // The network thread only goes away when the process exits.
        let _ = self.tx.send(msg);
    }

    fn set_remote(&mut self, on: bool) {
        if self.remote == on {
            return;
        }
        self.remote = on;
        self.move_rest = (0.0, 0.0);
        self.wheel_rest = (0.0, 0.0);
        ffi::freeze_cursor(on);
        if on {
            println!("▶ Mengontrol WINDOWS  (tekan ⌃⌥R untuk kembali ke Mac)");
        } else {
            self.send(Msg::ReleaseAll);
            println!("◀ Kembali mengontrol MAC");
        }
    }

    fn handle(&mut self, etype: u32, event: CGEventRef) -> Verdict {
        if etype == ffi::TAP_DISABLED_BY_TIMEOUT || etype == ffi::TAP_DISABLED_BY_USER_INPUT {
            ffi::enable_tap(self.tap);
            return Verdict::Pass;
        }

        // Never keep swallowing input once the link to Windows is gone.
        if self.remote && !self.connected.load(Ordering::Relaxed) {
            self.set_remote(false);
            eprintln!("Koneksi ke Windows putus: kontrol dikembalikan ke Mac.");
        }

        if etype == ffi::KEY_DOWN || etype == ffi::KEY_UP {
            let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
            let flags = ffi::flags(event);
            let hotkey_mods = flags & (ffi::FLAG_CONTROL | ffi::FLAG_OPTION | ffi::FLAG_COMMAND)
                == ffi::FLAG_CONTROL | ffi::FLAG_OPTION;
            if keycode == keymap::KEY_R && hotkey_mods {
                let first_press = etype == ffi::KEY_DOWN && ffi::int_field(event, ffi::KEY_AUTOREPEAT) == 0;
                if first_press {
                    self.toggle();
                }
                return Verdict::Swallow;
            }
        }

        if !self.remote {
            return Verdict::Pass;
        }

        match etype {
            ffi::KEY_DOWN | ffi::KEY_UP => {
                let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
                self.send_key(keycode, etype == ffi::KEY_DOWN);
            }
            ffi::FLAGS_CHANGED => self.modifier(event),
            ffi::MOUSE_MOVED | ffi::LEFT_MOUSE_DRAGGED | ffi::RIGHT_MOUSE_DRAGGED | ffi::OTHER_MOUSE_DRAGGED => {
                self.motion(event)
            }
            ffi::LEFT_MOUSE_DOWN => self.send(Msg::MouseButton { button: Button::Left, down: true }),
            ffi::LEFT_MOUSE_UP => self.send(Msg::MouseButton { button: Button::Left, down: false }),
            ffi::RIGHT_MOUSE_DOWN => self.send(Msg::MouseButton { button: Button::Right, down: true }),
            ffi::RIGHT_MOUSE_UP => self.send(Msg::MouseButton { button: Button::Right, down: false }),
            ffi::OTHER_MOUSE_DOWN | ffi::OTHER_MOUSE_UP => {
                let button = match ffi::int_field(event, ffi::MOUSE_BUTTON_NUMBER) {
                    2 => Button::Middle,
                    3 => Button::Back,
                    4 => Button::Forward,
                    _ => return Verdict::Swallow,
                };
                self.send(Msg::MouseButton { button, down: etype == ffi::OTHER_MOUSE_DOWN });
            }
            ffi::SCROLL_WHEEL => self.wheel(event),
            // Trackpad gestures: keep them away from macOS while remote.
            _ => {}
        }
        Verdict::Swallow
    }

    fn toggle(&mut self) {
        if self.remote {
            self.set_remote(false);
        } else if self.connected.load(Ordering::Relaxed) {
            self.set_remote(true);
        } else {
            eprintln!("Belum terhubung ke Windows; tunggu sampai status 'Terhubung'.");
        }
    }

    fn send_key(&self, mac_keycode: u16, down: bool) {
        match keymap::map(mac_keycode, self.settings.mac_shortcuts) {
            Some(WinKey::Scan(scan, extended)) => self.send(Msg::Key { scan, extended, down }),
            Some(WinKey::Vk(vk)) => self.send(Msg::VirtualKey { vk, down }),
            None => {}
        }
    }

    /// Modifier keys arrive as `FlagsChanged`; the device bits say whether
    /// this one went down or up.
    fn modifier(&self, event: CGEventRef) {
        let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
        if keycode == keymap::CAPS_LOCK {
            // macOS reports each toggle once; Windows toggles on a press.
            self.send_key(keycode, true);
            self.send_key(keycode, false);
        } else if let Some(bit) = keymap::modifier_bit(keycode) {
            self.send_key(keycode, ffi::flags(event) & bit != 0);
        }
    }

    fn motion(&mut self, event: CGEventRef) {
        let speed = self.settings.speed;
        let x = ffi::double_field(event, ffi::MOUSE_DELTA_X) * speed + self.move_rest.0;
        let y = ffi::double_field(event, ffi::MOUSE_DELTA_Y) * speed + self.move_rest.1;
        let (dx, dy) = (x.trunc(), y.trunc());
        self.move_rest = (x - dx, y - dy);
        if dx != 0.0 || dy != 0.0 {
            self.send(Msg::MouseMove { dx: dx as i32, dy: dy as i32 });
        }
    }

    fn wheel(&mut self, event: CGEventRef) {
        let (v, h) = if ffi::int_field(event, ffi::SCROLL_IS_CONTINUOUS) != 0 {
            // Trackpad / Magic Mouse: pixel deltas.
            let k = self.settings.scroll;
            (
                ffi::double_field(event, ffi::SCROLL_POINT_DELTA_AXIS_1) * k,
                ffi::double_field(event, ffi::SCROLL_POINT_DELTA_AXIS_2) * k,
            )
        } else {
            // Notched wheel: whole lines, 120 Windows units each.
            (
                ffi::int_field(event, ffi::SCROLL_DELTA_AXIS_1) as f64 * 120.0,
                ffi::int_field(event, ffi::SCROLL_DELTA_AXIS_2) as f64 * 120.0,
            )
        };
        // macOS positive horizontal means "scroll left"; Windows means right.
        let sign = if self.settings.invert_scroll { -1.0 } else { 1.0 };
        let v = v * sign + self.wheel_rest.0;
        let h = -h * sign + self.wheel_rest.1;
        let (vi, hi) = (v.trunc(), h.trunc());
        self.wheel_rest = (v - vi, h - hi);
        if vi != 0.0 || hi != 0.0 {
            self.send(Msg::Wheel { vertical: vi as i32, horizontal: hi as i32 });
        }
    }
}

/// The C callback handed to `CGEventTapCreate`; `user` is the leaked `Capture`.
pub extern "C" fn tap_callback(
    _proxy: *mut std::ffi::c_void,
    etype: u32,
    event: CGEventRef,
    user: *mut std::ffi::c_void,
) -> CGEventRef {
    // SAFETY: `user` is the `Box<Capture>` leaked in `main`, and the callback
    // only runs on the main thread's run loop, so this is the only reference.
    let capture = unsafe { &mut *(user as *mut Capture) };
    match capture.handle(etype, event) {
        Verdict::Pass => event,
        Verdict::Swallow => ptr::null_mut(),
    }
}
