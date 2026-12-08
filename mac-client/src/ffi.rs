//! The handful of Quartz / CoreFoundation calls the client needs.

use std::ffi::c_void;

pub type CGEventRef = *mut c_void;
pub type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFStringRef = *const c_void;

pub type TapCallback =
    extern "C" fn(proxy: *mut c_void, etype: u32, event: CGEventRef, user: *mut c_void) -> CGEventRef;

// CGEventTapLocation / placement / options.
pub const SESSION_EVENT_TAP: u32 = 1;
pub const HEAD_INSERT: u32 = 0;
pub const TAP_OPTION_DEFAULT: u32 = 0;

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
/// from macOS while Windows is being controlled.
pub const EVENT_MASK: u64 = {
    let types = [
        LEFT_MOUSE_DOWN, LEFT_MOUSE_UP, RIGHT_MOUSE_DOWN, RIGHT_MOUSE_UP, MOUSE_MOVED,
        LEFT_MOUSE_DRAGGED, RIGHT_MOUSE_DRAGGED, KEY_DOWN, KEY_UP, FLAGS_CHANGED, SCROLL_WHEEL,
        OTHER_MOUSE_DOWN, OTHER_MOUSE_UP, OTHER_MOUSE_DRAGGED, 18, 19, 20, 29, 30, 31, 32,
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
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    fn CFMachPortCreateRunLoopSource(
        alloc: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
}

/// Whether this process (in practice: the terminal running it) has the
/// Accessibility permission an event-swallowing tap needs.
pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Creates an active session-level tap. Returns `None` when macOS refuses,
/// which almost always means a missing permission.
pub fn create_tap(callback: TapCallback, user: *mut c_void) -> Option<CFMachPortRef> {
    let tap = unsafe {
        CGEventTapCreate(SESSION_EVENT_TAP, HEAD_INSERT, TAP_OPTION_DEFAULT, EVENT_MASK, callback, user)
    };
    (!tap.is_null()).then_some(tap)
}

/// Attaches the tap to the current thread's run loop and runs it forever.
pub fn run_tap(tap: CFMachPortRef) -> ! {
    unsafe {
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        loop {
            CFRunLoopRun();
        }
    }
}

pub fn enable_tap(tap: CFMachPortRef) {
    unsafe { CGEventTapEnable(tap, true) }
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
