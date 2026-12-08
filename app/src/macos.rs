//! Hiding and showing the whole app through `NSApplication`: eframe cannot
//! un-hide a window it hid itself, because a hidden window gets no redraws.

use std::ffi::{c_char, c_void};

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

type Send0 = extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type Send1 = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void;
type SendBool = extern "C" fn(*mut c_void, *mut c_void, u8);

/// Sends a message to `[NSApplication sharedApplication]`.
unsafe fn ns_app() -> *mut c_void {
    let send: Send0 = std::mem::transmute(objc_msgSend as *const ());
    send(
        objc_getClass(c"NSApplication".as_ptr()),
        sel_registerName(c"sharedApplication".as_ptr()),
    )
}

/// Hides every window of the app (like ⌘H).
pub fn hide_app() {
    // SAFETY: AppKit messages with the signatures declared above; called on
    // the main thread by eframe's update loop and the tray handlers.
    unsafe {
        let send: Send1 = std::mem::transmute(objc_msgSend as *const ());
        send(
            ns_app(),
            sel_registerName(c"hide:".as_ptr()),
            std::ptr::null_mut(),
        );
    }
}

/// Un-hides the app and brings it to the front.
pub fn show_app() {
    // SAFETY: as above.
    unsafe {
        let app = ns_app();
        let send: Send1 = std::mem::transmute(objc_msgSend as *const ());
        send(
            app,
            sel_registerName(c"unhide:".as_ptr()),
            std::ptr::null_mut(),
        );
        let activate: SendBool = std::mem::transmute(objc_msgSend as *const ());
        activate(
            app,
            sel_registerName(c"activateIgnoringOtherApps:".as_ptr()),
            1,
        );
    }
}

/// Starts a fresh copy of the app bundle and exits this one. macOS reads
/// some privacy permissions (Input Monitoring) only when a process starts.
pub fn relaunch() {
    if let Some(bundle) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().nth(3).map(|p| p.to_path_buf()))
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
    {
        let _ = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 1; /usr/bin/open -n \"$0\"", &bundle.to_string_lossy()])
            .spawn();
    }
    std::process::exit(0);
}
