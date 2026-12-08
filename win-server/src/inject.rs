//! Applies protocol messages to the local machine, remembering what is held
//! down so a dropped connection never leaves a key or button stuck.

use std::collections::HashSet;

use rkb_proto::{Button, Msg};

/// Something that can synthesize input.
pub trait Backend: Send {
    fn key(&mut self, scan: u16, extended: bool, down: bool);
    fn virtual_key(&mut self, vk: u16, down: bool);
    fn mouse_move(&mut self, dx: i32, dy: i32);
    fn button(&mut self, button: Button, down: bool);
    fn wheel(&mut self, vertical: i32, horizontal: i32);
}

pub struct Injector {
    backend: Box<dyn Backend>,
    keys: HashSet<(u16, bool)>,
    virtual_keys: HashSet<u16>,
    buttons: HashSet<Button>,
}

impl Injector {
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Injector { backend, keys: HashSet::new(), virtual_keys: HashSet::new(), buttons: HashSet::new() }
    }

    pub fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Key { scan, extended, down } => {
                track(&mut self.keys, (scan, extended), down);
                self.backend.key(scan, extended, down);
            }
            Msg::VirtualKey { vk, down } => {
                track(&mut self.virtual_keys, vk, down);
                self.backend.virtual_key(vk, down);
            }
            Msg::MouseMove { dx, dy } => self.backend.mouse_move(dx, dy),
            Msg::MouseButton { button, down } => {
                track(&mut self.buttons, button, down);
                self.backend.button(button, down);
            }
            Msg::Wheel { vertical, horizontal } => self.backend.wheel(vertical, horizontal),
            Msg::ReleaseAll => self.release_all(),
            Msg::Ping => {}
        }
    }

    pub fn release_all(&mut self) {
        for (scan, extended) in self.keys.drain() {
            self.backend.key(scan, extended, false);
        }
        for vk in self.virtual_keys.drain() {
            self.backend.virtual_key(vk, false);
        }
        for button in self.buttons.drain() {
            self.backend.button(button, false);
        }
    }
}

fn track<T: Eq + std::hash::Hash>(held: &mut HashSet<T>, item: T, down: bool) {
    if down {
        held.insert(item);
    } else {
        held.remove(&item);
    }
}

/// Prints events instead of injecting them (`--dry-run`, and non-Windows).
pub struct Printer;

impl Backend for Printer {
    fn key(&mut self, scan: u16, extended: bool, down: bool) {
        let prefix = if extended { "E0 " } else { "" };
        println!("key   {prefix}{scan:02X} {}", if down { "down" } else { "up" });
    }
    fn virtual_key(&mut self, vk: u16, down: bool) {
        println!("vkey  {vk:#04X} {}", if down { "down" } else { "up" });
    }
    fn mouse_move(&mut self, dx: i32, dy: i32) {
        println!("move  {dx:+} {dy:+}");
    }
    fn button(&mut self, button: Button, down: bool) {
        println!("mouse {button:?} {}", if down { "down" } else { "up" });
    }
    fn wheel(&mut self, vertical: i32, horizontal: i32) {
        println!("wheel v={vertical:+} h={horizontal:+}");
    }
}

#[cfg(windows)]
pub use windows::SendInputBackend;

#[cfg(windows)]
mod windows {
    use std::mem::size_of;

    use rkb_proto::Button;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
        MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    };

    use super::Backend;

    const XBUTTON1: i32 = 1;
    const XBUTTON2: i32 = 2;

    /// Injects input with `SendInput`.
    pub struct SendInputBackend;

    fn send(input: INPUT) {
        // SAFETY: one fully initialized INPUT, with its correct size.
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
    }

    fn keyboard(vk: u16, scan: u16, flags: u32) {
        send(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        });
    }

    fn mouse(dx: i32, dy: i32, data: i32, flags: u32) {
        send(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        });
    }

    impl Backend for SendInputBackend {
        fn key(&mut self, scan: u16, extended: bool, down: bool) {
            let mut flags = KEYEVENTF_SCANCODE;
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                flags |= KEYEVENTF_KEYUP;
            }
            keyboard(0, scan, flags);
        }

        fn virtual_key(&mut self, vk: u16, down: bool) {
            keyboard(vk, 0, if down { 0 } else { KEYEVENTF_KEYUP });
        }

        fn mouse_move(&mut self, dx: i32, dy: i32) {
            mouse(dx, dy, 0, MOUSEEVENTF_MOVE);
        }

        fn button(&mut self, button: Button, down: bool) {
            let (flags, data) = match (button, down) {
                (Button::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (Button::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                (Button::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (Button::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (Button::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (Button::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (Button::Back, true) => (MOUSEEVENTF_XDOWN, XBUTTON1),
                (Button::Back, false) => (MOUSEEVENTF_XUP, XBUTTON1),
                (Button::Forward, true) => (MOUSEEVENTF_XDOWN, XBUTTON2),
                (Button::Forward, false) => (MOUSEEVENTF_XUP, XBUTTON2),
            };
            mouse(0, 0, data, flags);
        }

        fn wheel(&mut self, vertical: i32, horizontal: i32) {
            if vertical != 0 {
                mouse(0, 0, vertical, MOUSEEVENTF_WHEEL);
            }
            if horizontal != 0 {
                mouse(0, 0, horizontal, MOUSEEVENTF_HWHEEL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<String>>>);

    impl Backend for Log {
        fn key(&mut self, scan: u16, extended: bool, down: bool) {
            self.0.lock().unwrap().push(format!("key {scan} {extended} {down}"));
        }
        fn virtual_key(&mut self, vk: u16, down: bool) {
            self.0.lock().unwrap().push(format!("vk {vk} {down}"));
        }
        fn mouse_move(&mut self, _: i32, _: i32) {}
        fn button(&mut self, button: Button, down: bool) {
            self.0.lock().unwrap().push(format!("btn {button:?} {down}"));
        }
        fn wheel(&mut self, _: i32, _: i32) {}
    }

    #[test]
    fn release_all_lifts_only_what_is_still_held() {
        let log = Log::default();
        let mut inj = Injector::new(Box::new(log.clone()));
        inj.apply(Msg::Key { scan: 0x1D, extended: false, down: true });
        inj.apply(Msg::Key { scan: 0x2E, extended: false, down: true });
        inj.apply(Msg::Key { scan: 0x2E, extended: false, down: false });
        inj.apply(Msg::MouseButton { button: Button::Left, down: true });
        log.0.lock().unwrap().clear();

        inj.release_all();
        let mut released = log.0.lock().unwrap().clone();
        released.sort();
        assert_eq!(released, ["btn Left false", "key 29 false false"]);

        log.0.lock().unwrap().clear();
        inj.release_all();
        assert!(log.0.lock().unwrap().is_empty());
    }
}
