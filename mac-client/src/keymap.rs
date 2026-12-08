//! Mac virtual key codes (`kVK_*`) to Windows keys.

/// A Windows key: a set-1 scan code (with the E0 "extended" prefix flag), or
/// a virtual-key code for keys that are better sent that way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WinKey {
    Scan(u16, bool),
    Vk(u16),
}

const fn s(code: u16) -> Option<WinKey> {
    Some(WinKey::Scan(code, false))
}

const fn e(code: u16) -> Option<WinKey> {
    Some(WinKey::Scan(code, true))
}

const L_CTRL: Option<WinKey> = s(0x1D);
const R_CTRL: Option<WinKey> = e(0x1D);
const L_WIN: Option<WinKey> = e(0x5B);
const R_WIN: Option<WinKey> = e(0x5C);

/// Maps a Mac key code. With `mac_shortcuts`, Command becomes Ctrl (so
/// ⌘C / ⌘V / ⌘Z behave as on the Mac) and Control becomes the Windows key;
/// without it, Command is the Windows key and Control is Ctrl.
pub fn map(mac: u16, mac_shortcuts: bool) -> Option<WinKey> {
    match mac {
        // Letters.
        0x00 => s(0x1E), // A
        0x0B => s(0x30), // B
        0x08 => s(0x2E), // C
        0x02 => s(0x20), // D
        0x0E => s(0x12), // E
        0x03 => s(0x21), // F
        0x05 => s(0x22), // G
        0x04 => s(0x23), // H
        0x22 => s(0x17), // I
        0x26 => s(0x24), // J
        0x28 => s(0x25), // K
        0x25 => s(0x26), // L
        0x2E => s(0x32), // M
        0x2D => s(0x31), // N
        0x1F => s(0x18), // O
        0x23 => s(0x19), // P
        0x0C => s(0x10), // Q
        0x0F => s(0x13), // R
        0x01 => s(0x1F), // S
        0x11 => s(0x14), // T
        0x20 => s(0x16), // U
        0x09 => s(0x2F), // V
        0x0D => s(0x11), // W
        0x07 => s(0x2D), // X
        0x10 => s(0x15), // Y
        0x06 => s(0x2C), // Z

        // Number row.
        0x12 => s(0x02), // 1
        0x13 => s(0x03), // 2
        0x14 => s(0x04), // 3
        0x15 => s(0x05), // 4
        0x17 => s(0x06), // 5
        0x16 => s(0x07), // 6
        0x1A => s(0x08), // 7
        0x1C => s(0x09), // 8
        0x19 => s(0x0A), // 9
        0x1D => s(0x0B), // 0
        0x1B => s(0x0C), // -
        0x18 => s(0x0D), // =

        // Punctuation.
        0x21 => s(0x1A), // [
        0x1E => s(0x1B), // ]
        0x2A => s(0x2B), // backslash
        0x29 => s(0x27), // ;
        0x27 => s(0x28), // '
        0x32 => s(0x29), // `
        0x2B => s(0x33), // ,
        0x2F => s(0x34), // .
        0x2C => s(0x35), // /
        0x0A => s(0x56), // ISO § key → 102nd key

        // Editing and whitespace.
        0x24 => s(0x1C), // Return
        0x30 => s(0x0F), // Tab
        0x31 => s(0x39), // Space
        0x33 => s(0x0E), // Delete → Backspace
        0x35 => s(0x01), // Escape
        0x75 => e(0x53), // Forward Delete → Delete
        0x72 => e(0x52), // Help → Insert

        // Navigation.
        0x73 => e(0x47), // Home
        0x77 => e(0x4F), // End
        0x74 => e(0x49), // Page Up
        0x79 => e(0x51), // Page Down
        0x7B => e(0x4B), // Left
        0x7C => e(0x4D), // Right
        0x7D => e(0x50), // Down
        0x7E => e(0x48), // Up

        // Modifiers.
        0x38 => s(0x2A), // Left Shift
        0x3C => s(0x36), // Right Shift
        0x39 => s(0x3A), // Caps Lock
        0x3A => s(0x38), // Left Option → Left Alt
        0x3D => e(0x38), // Right Option → Right Alt
        0x37 => {
            if mac_shortcuts {
                L_CTRL
            } else {
                L_WIN
            }
        } // Left Command
        0x36 => {
            if mac_shortcuts {
                R_CTRL
            } else {
                R_WIN
            }
        } // Right Command
        0x3B => {
            if mac_shortcuts {
                L_WIN
            } else {
                L_CTRL
            }
        } // Left Control
        0x3E => {
            if mac_shortcuts {
                R_WIN
            } else {
                R_CTRL
            }
        } // Right Control

        // Function keys.
        0x7A => s(0x3B), // F1
        0x78 => s(0x3C), // F2
        0x63 => s(0x3D), // F3
        0x76 => s(0x3E), // F4
        0x60 => s(0x3F), // F5
        0x61 => s(0x40), // F6
        0x62 => s(0x41), // F7
        0x64 => s(0x42), // F8
        0x65 => s(0x43), // F9
        0x6D => s(0x44), // F10
        0x67 => s(0x57), // F11
        0x6F => s(0x58), // F12
        0x69 => s(0x64), // F13
        0x6B => s(0x65), // F14
        0x71 => s(0x66), // F15
        0x6A => s(0x67), // F16
        0x40 => s(0x68), // F17
        0x4F => s(0x69), // F18
        0x50 => s(0x6A), // F19
        0x5A => s(0x6B), // F20

        // Keypad.
        0x52 => s(0x52), // 0
        0x53 => s(0x4F), // 1
        0x54 => s(0x50), // 2
        0x55 => s(0x51), // 3
        0x56 => s(0x4B), // 4
        0x57 => s(0x4C), // 5
        0x58 => s(0x4D), // 6
        0x59 => s(0x47), // 7
        0x5B => s(0x48), // 8
        0x5C => s(0x49), // 9
        0x41 => s(0x53), // .
        0x43 => s(0x37), // *
        0x45 => s(0x4E), // +
        0x4E => s(0x4A), // -
        0x4B => e(0x35), // /
        0x4C => e(0x1C), // Enter
        0x51 => s(0x0D), // = (no Windows keypad equivalent)
        0x47 => s(0x45), // Clear → Num Lock

        // Media keys on external keyboards.
        0x4A => Some(WinKey::Vk(0xAD)), // Mute
        0x49 => Some(WinKey::Vk(0xAE)), // Volume Down
        0x48 => Some(WinKey::Vk(0xAF)), // Volume Up

        // Fn (0x3F) and anything unknown is not forwarded.
        _ => None,
    }
}

/// The device-dependent flag bit macOS sets while a given modifier key is
/// held, which tells a `FlagsChanged` event's press from its release.
pub fn modifier_bit(mac: u16) -> Option<u64> {
    Some(match mac {
        0x3B => 0x0000_0001, // Left Control
        0x38 => 0x0000_0002, // Left Shift
        0x3C => 0x0000_0004, // Right Shift
        0x37 => 0x0000_0008, // Left Command
        0x36 => 0x0000_0010, // Right Command
        0x3A => 0x0000_0020, // Left Option
        0x3D => 0x0000_0040, // Right Option
        0x3E => 0x0000_2000, // Right Control
        _ => return None,
    })
}

pub const CAPS_LOCK: u16 = 0x39;
pub const KEY_R: u16 = 0x0F;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_mac_keys_share_a_windows_key() {
        // Keypad '=' deliberately reuses the main '=' key.
        let mut seen = std::collections::HashMap::new();
        for mac in (0u16..0x80).filter(|&k| k != 0x51) {
            if let Some(win) = map(mac, true) {
                if let Some(prev) = seen.insert(win, mac) {
                    panic!("mac keys {prev:#x} and {mac:#x} both map to {win:?}");
                }
            }
        }
        assert!(seen.len() > 100);
    }

    #[test]
    fn command_swap() {
        assert_eq!(map(0x37, true), L_CTRL);
        assert_eq!(map(0x3B, true), L_WIN);
        assert_eq!(map(0x37, false), L_WIN);
        assert_eq!(map(0x3B, false), L_CTRL);
    }
}
