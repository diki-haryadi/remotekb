//! The handful of Quartz / CoreFoundation calls the client needs.

use std::ffi::c_void;

pub type CGEventRef = *mut c_void;
pub type CFMachPortRef = *mut c_void;
pub type CFRunLoopRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFStringRef = *const c_void;
type CFTypeRef = *const c_void;
type CFDictionaryRef = *const c_void;

pub type TapCallback = extern "C" fn(
    proxy: *mut c_void,
    etype: u32,
    event: CGEventRef,
    user: *mut c_void,
) -> CGEventRef;

// CGEventTapLocation / placement / options.
const SESSION_EVENT_TAP: u32 = 1;
const HEAD_INSERT: u32 = 0;
const TAP_OPTION_DEFAULT: u32 = 0;

// CGEventType.
pub const LEFT_MOUSE_DOWN: u32 = 1;
pub const LEFT_MOUSE_UP: u32 = 2;
pub const RIGHT_MOUSE_DOWN: u32 = 3;
pub const RIGHT_MOUSE_UP: u32 = 4;
pub const MOUSE_MOVED: u32 = 5;
pub const LEFT_MOUSE_DRAGGED: u32 = 6;
pub const RIGHT_MOUSE_DRAGGED: u32 = 7;
pub const KEY_DOWN: u32 = 10;
pub const KEY_UP: u32 = 11;
pub const FLAGS_CHANGED: u32 = 12;
pub const SCROLL_WHEEL: u32 = 22;
pub const OTHER_MOUSE_DOWN: u32 = 25;
pub const OTHER_MOUSE_UP: u32 = 26;
pub const OTHER_MOUSE_DRAGGED: u32 = 27;
pub const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
pub const TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

/// Every event type the tap listens to: keyboard, mouse, scroll and the
/// trackpad gesture types (rotate 18, begin/end 19-20, gesture 29,
/// magnify 30, swipe 31, smart magnify 32), so gestures can be held back
/// from macOS while the other computer is being controlled.
const EVENT_MASK: u64 = {
    let types = [
        LEFT_MOUSE_DOWN,
        LEFT_MOUSE_UP,
        RIGHT_MOUSE_DOWN,
        RIGHT_MOUSE_UP,
        MOUSE_MOVED,
        LEFT_MOUSE_DRAGGED,
        RIGHT_MOUSE_DRAGGED,
        KEY_DOWN,
        KEY_UP,
        FLAGS_CHANGED,
        SCROLL_WHEEL,
        OTHER_MOUSE_DOWN,
        OTHER_MOUSE_UP,
        OTHER_MOUSE_DRAGGED,
        18,
        19,
        20,
        29,
        30,
        31,
        32,
    ];
    let mut mask = 0u64;
    let mut i = 0;
    while i < types.len() {
        mask |= 1 << types[i];
        i += 1;
    }
    mask
};

// CGEventField.
pub const MOUSE_BUTTON_NUMBER: u32 = 3;
pub const MOUSE_DELTA_X: u32 = 4;
pub const MOUSE_DELTA_Y: u32 = 5;
pub const KEY_AUTOREPEAT: u32 = 8;
pub const KEY_KEYCODE: u32 = 9;
pub const SCROLL_DELTA_AXIS_1: u32 = 11;
pub const SCROLL_DELTA_AXIS_2: u32 = 12;
pub const SCROLL_IS_CONTINUOUS: u32 = 88;
pub const SCROLL_POINT_DELTA_AXIS_1: u32 = 96;
pub const SCROLL_POINT_DELTA_AXIS_2: u32 = 97;

// CGEventFlags.
pub const FLAG_CONTROL: u64 = 0x0004_0000;
pub const FLAG_OPTION: u64 = 0x0008_0000;
pub const FLAG_COMMAND: u64 = 0x0010_0000;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventGetDoubleValueField(event: CGEventRef, field: u32) -> f64;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFMachPortCreateRunLoopSource(
        alloc: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: CFRunLoopRef);
    fn CFRelease(cf: CFTypeRef);
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
}

/// An event tap attached to the run loop of the thread that created it.
pub struct Tap {
    port: CFMachPortRef,
    source: CFRunLoopSourceRef,
    pub run_loop: CFRunLoopRef,
}

impl Tap {
    /// Creates an active session-level tap on the current thread's run loop.
    /// Returns `None` when macOS refuses, which almost always means a
    /// missing permission.
    pub fn new(callback: TapCallback, user: *mut c_void) -> Option<Tap> {
        // SAFETY: plain CoreGraphics / CoreFoundation calls; every object
        // created here is released in `Drop`.
        unsafe {
            let port = CGEventTapCreate(
                SESSION_EVENT_TAP,
                HEAD_INSERT,
                TAP_OPTION_DEFAULT,
                EVENT_MASK,
                callback,
                user,
            );
            if port.is_null() {
                return None;
            }
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
            let run_loop = CFRunLoopGetCurrent();
            CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
            CGEventTapEnable(port, true);
            Some(Tap {
                port,
                source,
                run_loop,
            })
        }
    }

    pub fn port(&self) -> CFMachPortRef {
        self.port
    }

    /// Runs the current thread's run loop until [`stop_run_loop`] is called.
    pub fn run(&self) {
        unsafe { CFRunLoopRun() }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        unsafe {
            CGEventTapEnable(self.port, false);
            CFMachPortInvalidate(self.port);
            CFRelease(self.source);
            CFRelease(self.port);
        }
    }
}

/// Makes a run loop's `CFRunLoopRun` return. Safe to call from any thread.
pub fn stop_run_loop(run_loop: CFRunLoopRef) {
    unsafe { CFRunLoopStop(run_loop) }
}

pub fn enable_tap(port: CFMachPortRef) {
    unsafe { CGEventTapEnable(port, true) }
}

pub fn int_field(event: CGEventRef, field: u32) -> i64 {
    unsafe { CGEventGetIntegerValueField(event, field) }
}

pub fn double_field(event: CGEventRef, field: u32) -> f64 {
    unsafe { CGEventGetDoubleValueField(event, field) }
}

pub fn flags(event: CGEventRef) -> u64 {
    unsafe { CGEventGetFlags(event) }
}

/// Freezes (or releases) the Mac cursor. While frozen, motion still
/// arrives as deltas but the on-screen cursor stays put and hidden.
pub fn freeze_cursor(freeze: bool) {
    unsafe {
        CGAssociateMouseAndMouseCursorPosition(u32::from(!freeze));
        let display = CGMainDisplayID();
        if freeze {
            CGDisplayHideCursor(display);
        } else {
            CGDisplayShowCursor(display);
        }
    }
}

/// The macOS privacy permissions the client needs.
pub mod permissions {
    use super::*;

    /// Accessibility: required to hold input back from macOS while the
    /// other computer is being controlled.
    pub fn accessibility() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    /// Shows the system prompt that leads to the Accessibility setting.
    pub fn request_accessibility() {
        unsafe {
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let options = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            );
            AXIsProcessTrustedWithOptions(options);
            CFRelease(options);
        }
    }

    /// Input Monitoring: required to read the keyboard at all.
    pub fn input_monitoring() -> bool {
        unsafe { CGPreflightListenEventAccess() }
    }

    pub fn request_input_monitoring() {
        unsafe {
            CGRequestListenEventAccess();
        }
    }

    /// Opens a Privacy & Security pane in System Settings, e.g.
    /// `Privacy_Accessibility` or `Privacy_ListenEvent`.
    pub fn open_settings(pane: &str) {
        let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}
