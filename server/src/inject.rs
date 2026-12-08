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
        Injector {
            backend,
            keys: HashSet::new(),
            virtual_keys: HashSet::new(),
            buttons: HashSet::new(),
        }
    }

    pub fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Key {
                scan,
                extended,
                down,
            } => {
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
            Msg::Wheel {
                vertical,
                horizontal,
            } => self.backend.wheel(vertical, horizontal),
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
        println!(
            "key   {prefix}{scan:02X} {}",
            if down { "down" } else { "up" }
        );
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
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
        MOUSEEVENTF_XUP, MOUSEINPUT,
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
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }

    fn mouse(dx: i32, dy: i32, data: i32, flags: u32) {
        send(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as _,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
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

#[cfg(target_os = "linux")]
pub use linux::UinputBackend;

#[cfg(target_os = "linux")]
mod linux {
    //! A virtual keyboard + mouse made with `/dev/uinput`. Works under X11,
    //! Wayland and the text console alike.

    use std::fs::{File, OpenOptions};
    use std::io::{self, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    use rkb_proto::Button;

    use super::Backend;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_REL: u16 = 0x02;
    const SYN_REPORT: u16 = 0;
    const REL_X: u16 = 0x00;
    const REL_Y: u16 = 0x01;
    const REL_HWHEEL: u16 = 0x06;
    const REL_WHEEL: u16 = 0x08;
    const REL_WHEEL_HI_RES: u16 = 0x0B;
    const REL_HWHEEL_HI_RES: u16 = 0x0C;
    const BTN_LEFT: u16 = 0x110;
    const BTN_RIGHT: u16 = 0x111;
    const BTN_MIDDLE: u16 = 0x112;
    const BTN_SIDE: u16 = 0x113;
    const BTN_EXTRA: u16 = 0x114;
    const BUS_VIRTUAL: u16 = 0x06;

    const fn iow(nr: u64, size: u64) -> u64 {
        (1 << 30) | (size << 16) | ((b'U' as u64) << 8) | nr
    }
    const UI_DEV_CREATE: u64 = (b'U' as u64) << 8 | 1;
    const UI_DEV_DESTROY: u64 = (b'U' as u64) << 8 | 2;
    const UI_DEV_SETUP: u64 = iow(3, std::mem::size_of::<UinputSetup>() as u64);
    const UI_SET_EVBIT: u64 = iow(100, 4);
    const UI_SET_KEYBIT: u64 = iow(101, 4);
    const UI_SET_RELBIT: u64 = iow(102, 4);

    #[repr(C)]
    struct InputId {
        bustype: u16,
        vendor: u16,
        product: u16,
        version: u16,
    }

    #[repr(C)]
    struct UinputSetup {
        id: InputId,
        name: [u8; 80],
        ff_effects_max: u32,
    }

    #[repr(C)]
    struct InputEvent {
        time: libc::timeval,
        kind: u16,
        code: u16,
        value: i32,
    }

    /// Injects input through a uinput virtual device.
    pub struct UinputBackend {
        device: File,
        wheel_rest: (i32, i32),
    }

    fn ioctl(file: &File, request: u64, arg: libc::c_ulong) -> io::Result<()> {
        // SAFETY: plain uinput ioctls on an open uinput descriptor; pointer
        // arguments point to live, correctly laid out structs.
        if unsafe { libc::ioctl(file.as_raw_fd(), request as _, arg) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    impl UinputBackend {
        pub fn new() -> io::Result<Self> {
            let device = OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open("/dev/uinput")
                .map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!(
                            "/dev/uinput: {e}. Jalankan scripts/install-linux.sh (aturan udev + grup input), \
                             lalu logout/login."
                        ),
                    )
                })?;

            ioctl(&device, UI_SET_EVBIT, EV_KEY.into())?;
            ioctl(&device, UI_SET_EVBIT, EV_REL.into())?;
            ioctl(&device, UI_SET_EVBIT, EV_SYN.into())?;
            for key in (1..=248).chain(BTN_LEFT..=BTN_EXTRA) {
                ioctl(&device, UI_SET_KEYBIT, key.into())?;
            }
            for rel in [
                REL_X,
                REL_Y,
                REL_WHEEL,
                REL_HWHEEL,
                REL_WHEEL_HI_RES,
                REL_HWHEEL_HI_RES,
            ] {
                ioctl(&device, UI_SET_RELBIT, rel.into())?;
            }

            let mut setup = UinputSetup {
                id: InputId {
                    bustype: BUS_VIRTUAL,
                    vendor: 0x524b,
                    product: 0x0001,
                    version: 1,
                },
                name: [0; 80],
                ff_effects_max: 0,
            };
            let name = b"RemoteKB virtual input";
            setup.name[..name.len()].copy_from_slice(name);
            ioctl(
                &device,
                UI_DEV_SETUP,
                &setup as *const UinputSetup as libc::c_ulong,
            )?;
            ioctl(&device, UI_DEV_CREATE, 0)?;
            Ok(UinputBackend {
                device,
                wheel_rest: (0, 0),
            })
        }

        fn emit(&mut self, events: &[(u16, u16, i32)]) {
            let mut bytes =
                Vec::with_capacity((events.len() + 1) * std::mem::size_of::<InputEvent>());
            for &(kind, code, value) in events.iter().chain([(EV_SYN, SYN_REPORT, 0)].iter()) {
                let event = InputEvent {
                    time: libc::timeval {
                        tv_sec: 0,
                        tv_usec: 0,
                    },
                    kind,
                    code,
                    value,
                };
                // SAFETY: InputEvent is a plain repr(C) struct of integers.
                let raw = unsafe {
                    std::slice::from_raw_parts(
                        &event as *const InputEvent as *const u8,
                        std::mem::size_of::<InputEvent>(),
                    )
                };
                bytes.extend_from_slice(raw);
            }
            let _ = self.device.write_all(&bytes);
        }
    }

    impl Drop for UinputBackend {
        fn drop(&mut self) {
            let _ = ioctl(&self.device, UI_DEV_DESTROY, 0);
        }
    }

    /// Windows set-1 scan code to Linux input key code. Below 0x59 the two
    /// numbering schemes are the same.
    pub(super) fn linux_key(scan: u16, extended: bool) -> Option<u16> {
        if !extended {
            return match scan {
                0x01..=0x58 => Some(scan),
                0x64..=0x6B => Some(scan - 0x64 + 183), // F13-F20
                _ => None,
            };
        }
        Some(match scan {
            0x1C => 96,  // keypad Enter
            0x1D => 97,  // right Ctrl
            0x35 => 98,  // keypad /
            0x38 => 100, // right Alt
            0x47 => 102, // Home
            0x48 => 103, // Up
            0x49 => 104, // Page Up
            0x4B => 105, // Left
            0x4D => 106, // Right
            0x4F => 107, // End
            0x50 => 108, // Down
            0x51 => 109, // Page Down
            0x52 => 110, // Insert
            0x53 => 111, // Delete
            0x5B => 125, // left Meta
            0x5C => 126, // right Meta
            0x5D => 127, // Menu
            _ => return None,
        })
    }

    fn key_value(down: bool) -> i32 {
        i32::from(down)
    }

    impl Backend for UinputBackend {
        fn key(&mut self, scan: u16, extended: bool, down: bool) {
            if let Some(code) = linux_key(scan, extended) {
                self.emit(&[(EV_KEY, code, key_value(down))]);
            }
        }

        fn virtual_key(&mut self, vk: u16, down: bool) {
            let code = match vk {
                0xAD => 113, // Mute
                0xAE => 114, // Volume Down
                0xAF => 115, // Volume Up
                _ => return,
            };
            self.emit(&[(EV_KEY, code, key_value(down))]);
        }

        fn mouse_move(&mut self, dx: i32, dy: i32) {
            self.emit(&[(EV_REL, REL_X, dx), (EV_REL, REL_Y, dy)]);
        }

        fn button(&mut self, button: Button, down: bool) {
            let code = match button {
                Button::Left => BTN_LEFT,
                Button::Right => BTN_RIGHT,
                Button::Middle => BTN_MIDDLE,
                Button::Back => BTN_SIDE,
                Button::Forward => BTN_EXTRA,
            };
            self.emit(&[(EV_KEY, code, key_value(down))]);
        }

        fn wheel(&mut self, vertical: i32, horizontal: i32) {
            // High-resolution events for smooth scrolling, plus whole notches
            // for programs that only read the classic axes.
            let mut events = Vec::with_capacity(4);
            let v = self.wheel_rest.0 + vertical;
            let h = self.wheel_rest.1 + horizontal;
            if vertical != 0 {
                events.push((EV_REL, REL_WHEEL_HI_RES, vertical));
            }
            if horizontal != 0 {
                events.push((EV_REL, REL_HWHEEL_HI_RES, horizontal));
            }
            if v / 120 != 0 {
                events.push((EV_REL, REL_WHEEL, v / 120));
            }
            if h / 120 != 0 {
                events.push((EV_REL, REL_HWHEEL, h / 120));
            }
            self.wheel_rest = (v % 120, h % 120);
            if !events.is_empty() {
                self.emit(&events);
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::linux::linux_key;

    #[test]
    fn scan_codes_map_to_linux_keys() {
        assert_eq!(linux_key(0x1E, false), Some(30)); // A
        assert_eq!(linux_key(0x58, false), Some(88)); // F12
        assert_eq!(linux_key(0x64, false), Some(183)); // F13
        assert_eq!(linux_key(0x48, true), Some(103)); // Up
        assert_eq!(linux_key(0x5B, true), Some(125)); // left Meta
        assert_eq!(linux_key(0x38, true), Some(100)); // right Alt
        assert_eq!(linux_key(0x7F, false), None);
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
            self.0
                .lock()
                .unwrap()
                .push(format!("key {scan} {extended} {down}"));
        }
        fn virtual_key(&mut self, vk: u16, down: bool) {
            self.0.lock().unwrap().push(format!("vk {vk} {down}"));
        }
        fn mouse_move(&mut self, _: i32, _: i32) {}
        fn button(&mut self, button: Button, down: bool) {
            self.0
                .lock()
                .unwrap()
                .push(format!("btn {button:?} {down}"));
        }
        fn wheel(&mut self, _: i32, _: i32) {}
    }

    #[test]
    fn release_all_lifts_only_what_is_still_held() {
        let log = Log::default();
        let mut inj = Injector::new(Box::new(log.clone()));
        inj.apply(Msg::Key {
            scan: 0x1D,
            extended: false,
            down: true,
        });
        inj.apply(Msg::Key {
            scan: 0x2E,
            extended: false,
            down: true,
        });
        inj.apply(Msg::Key {
            scan: 0x2E,
            extended: false,
            down: false,
        });
        inj.apply(Msg::MouseButton {
            button: Button::Left,
            down: true,
        });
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
