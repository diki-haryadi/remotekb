//! Turns Quartz events from the tap into protocol messages and decides which
//! events macOS still gets to see.

use std::ptr;
use std::sync::atomic::Ordering;

use rkb_proto::{Button, Msg};

use crate::ffi::{self, CGEventRef};
use crate::keymap::{self, WinKey};
use crate::{lock, Shared};

/// How input is translated. Can be changed while the client runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Pointer speed multiplier.
    pub speed: f64,
    /// Trackpad scroll multiplier, in Windows wheel units per pixel.
    pub scroll: f64,
    pub invert_scroll: bool,
    /// Command → Ctrl and Control → Windows key, so Mac shortcuts work.
    pub mac_shortcuts: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            speed: 1.0,
            scroll: 2.0,
            invert_scroll: false,
            mac_shortcuts: true,
        }
    }
}

/// State touched by every event; guarded by `Shared::capture`.
#[derive(Default)]
pub(crate) struct CaptureState {
    pub remote: bool,
    /// The tap's mach port, for re-enabling after a timeout.
    pub tap_port: usize,
    move_rest: (f64, f64),
    wheel_rest: (f64, f64),
}

pub(crate) enum Verdict {
    Pass,
    Swallow,
}

impl Shared {
    fn send(&self, msg: Msg) {
        // The network thread only goes away when the client stops.
        let _ = self.tx.send(Some(msg));
    }

    /// Switches between controlling this Mac and the other computer.
    /// Returns whether the requested state is now in effect.
    pub(crate) fn set_remote(&self, state: &mut CaptureState, on: bool) -> bool {
        if state.remote == on {
            return true;
        }
        if on && !self.connected.load(Ordering::Relaxed) {
            self.log("Belum terhubung; tunggu sampai status Terhubung.");
            return false;
        }
        state.remote = on;
        state.move_rest = (0.0, 0.0);
        state.wheel_rest = (0.0, 0.0);
        ffi::freeze_cursor(on);
        if on {
            self.log("▶ Mengontrol komputer lain (Control+Option+R untuk kembali)");
        } else {
            self.send(Msg::ReleaseAll);
            self.log("◀ Kembali mengontrol Mac");
        }
        true
    }

    pub(crate) fn handle(&self, etype: u32, event: CGEventRef) -> Verdict {
        let mut state = lock(&self.capture);
        if etype == ffi::TAP_DISABLED_BY_TIMEOUT || etype == ffi::TAP_DISABLED_BY_USER_INPUT {
            ffi::enable_tap(state.tap_port as ffi::CFMachPortRef);
            return Verdict::Pass;
        }

        // Never keep swallowing input once the link is gone.
        if state.remote && !self.connected.load(Ordering::Relaxed) {
            self.set_remote(&mut state, false);
        }

        if etype == ffi::KEY_DOWN || etype == ffi::KEY_UP {
            let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
            let hotkey_mods = ffi::flags(event)
                & (ffi::FLAG_CONTROL | ffi::FLAG_OPTION | ffi::FLAG_COMMAND)
                == ffi::FLAG_CONTROL | ffi::FLAG_OPTION;
            if keycode == keymap::KEY_R && hotkey_mods {
                let first_press =
                    etype == ffi::KEY_DOWN && ffi::int_field(event, ffi::KEY_AUTOREPEAT) == 0;
                if first_press {
                    let target = !state.remote;
                    self.set_remote(&mut state, target);
                }
                return Verdict::Swallow;
            }
        }

        if !state.remote {
            return Verdict::Pass;
        }

        let settings = self
            .settings
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        match etype {
            ffi::KEY_DOWN | ffi::KEY_UP => {
                let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
                self.send_key(&settings, keycode, etype == ffi::KEY_DOWN);
            }
            ffi::FLAGS_CHANGED => self.modifier(&settings, event),
            ffi::MOUSE_MOVED
            | ffi::LEFT_MOUSE_DRAGGED
            | ffi::RIGHT_MOUSE_DRAGGED
            | ffi::OTHER_MOUSE_DRAGGED => self.motion(&mut state, &settings, event),
            ffi::LEFT_MOUSE_DOWN => self.send(Msg::MouseButton {
                button: Button::Left,
                down: true,
            }),
            ffi::LEFT_MOUSE_UP => self.send(Msg::MouseButton {
                button: Button::Left,
                down: false,
            }),
            ffi::RIGHT_MOUSE_DOWN => self.send(Msg::MouseButton {
                button: Button::Right,
                down: true,
            }),
            ffi::RIGHT_MOUSE_UP => self.send(Msg::MouseButton {
                button: Button::Right,
                down: false,
            }),
            ffi::OTHER_MOUSE_DOWN | ffi::OTHER_MOUSE_UP => {
                let button = match ffi::int_field(event, ffi::MOUSE_BUTTON_NUMBER) {
                    2 => Button::Middle,
                    3 => Button::Back,
                    4 => Button::Forward,
                    _ => return Verdict::Swallow,
                };
                self.send(Msg::MouseButton {
                    button,
                    down: etype == ffi::OTHER_MOUSE_DOWN,
                });
            }
            ffi::SCROLL_WHEEL => self.wheel(&mut state, &settings, event),
            // Trackpad gestures: keep them away from macOS while remote.
            _ => {}
        }
        Verdict::Swallow
    }

    fn send_key(&self, settings: &Settings, mac_keycode: u16, down: bool) {
        match keymap::map(mac_keycode, settings.mac_shortcuts) {
            Some(WinKey::Scan(scan, extended)) => self.send(Msg::Key {
                scan,
                extended,
                down,
            }),
            Some(WinKey::Vk(vk)) => self.send(Msg::VirtualKey { vk, down }),
            None => {}
        }
    }

    /// Modifier keys arrive as `FlagsChanged`; the device bits say whether
    /// this one went down or up.
    fn modifier(&self, settings: &Settings, event: CGEventRef) {
        let keycode = ffi::int_field(event, ffi::KEY_KEYCODE) as u16;
        if keycode == keymap::CAPS_LOCK {
            // macOS reports each toggle once; the other side toggles on a press.
            self.send_key(settings, keycode, true);
            self.send_key(settings, keycode, false);
        } else if let Some(bit) = keymap::modifier_bit(keycode) {
            self.send_key(settings, keycode, ffi::flags(event) & bit != 0);
        }
    }

    fn motion(&self, state: &mut CaptureState, settings: &Settings, event: CGEventRef) {
        let x = ffi::double_field(event, ffi::MOUSE_DELTA_X) * settings.speed + state.move_rest.0;
        let y = ffi::double_field(event, ffi::MOUSE_DELTA_Y) * settings.speed + state.move_rest.1;
        let (dx, dy) = (x.trunc(), y.trunc());
        state.move_rest = (x - dx, y - dy);
        if dx != 0.0 || dy != 0.0 {
            self.send(Msg::MouseMove {
                dx: dx as i32,
                dy: dy as i32,
            });
        }
    }

    fn wheel(&self, state: &mut CaptureState, settings: &Settings, event: CGEventRef) {
        let (v, h) = if ffi::int_field(event, ffi::SCROLL_IS_CONTINUOUS) != 0 {
            // Trackpad / Magic Mouse: pixel deltas.
            (
                ffi::double_field(event, ffi::SCROLL_POINT_DELTA_AXIS_1) * settings.scroll,
                ffi::double_field(event, ffi::SCROLL_POINT_DELTA_AXIS_2) * settings.scroll,
            )
        } else {
            // Notched wheel: whole lines, 120 wheel units each.
            (
                ffi::int_field(event, ffi::SCROLL_DELTA_AXIS_1) as f64 * 120.0,
                ffi::int_field(event, ffi::SCROLL_DELTA_AXIS_2) as f64 * 120.0,
            )
        };
        // macOS positive horizontal means "scroll left"; Windows means right.
        let sign = if settings.invert_scroll { -1.0 } else { 1.0 };
        let v = v * sign + state.wheel_rest.0;
        let h = -h * sign + state.wheel_rest.1;
        let (vi, hi) = (v.trunc(), h.trunc());
        state.wheel_rest = (v - vi, h - hi);
        if vi != 0.0 || hi != 0.0 {
            self.send(Msg::Wheel {
                vertical: vi as i32,
                horizontal: hi as i32,
            });
        }
    }
}

/// The C callback handed to `CGEventTapCreate`; `user` is a `*const Shared`
/// kept alive by the tap thread for as long as the tap exists.
pub(crate) extern "C" fn tap_callback(
    _proxy: *mut std::ffi::c_void,
    etype: u32,
    event: CGEventRef,
    user: *mut std::ffi::c_void,
) -> CGEventRef {
    // SAFETY: see above; `Shared` is only used through shared references.
    let shared = unsafe { &*(user as *const Shared) };
    match shared.handle(etype, event) {
        Verdict::Pass => event,
        Verdict::Swallow => ptr::null_mut(),
    }
}
