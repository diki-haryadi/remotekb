//! Starting the app at login, hidden in the tray.
//!
//! - Windows: a Task Scheduler task with the highest privileges, so the
//!   server can also type into windows that run as Administrator.
//! - macOS: a LaunchAgent in `~/Library/LaunchAgents`.
//! - Linux: an XDG autostart entry in `~/.config/autostart`.

use std::path::PathBuf;

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("lokasi program tidak diketahui: {e}"))
}

#[cfg(windows)]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const TASK: &str = "RemoteKB";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn schtasks() -> Command {
        let mut command = Command::new("schtasks");
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }

    pub fn is_enabled() -> bool {
        schtasks()
            .args(["/Query", "/TN", TASK])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let output = if enabled {
            let exe = super::exe()?;
            schtasks()
                .args([
                    "/Create", "/F", "/TN", TASK, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR",
                ])
                .raw_arg(format!("\"\\\"{}\\\" --hidden\"", exe.display()))
                .output()
        } else {
            schtasks().args(["/Delete", "/F", "/TN", TASK]).output()
        }
        .map_err(|e| e.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            Err(format!(
                "{detail} (jalankan RemoteKB sebagai Administrator sekali untuk mengubah ini)"
            ))
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::fs;
    use std::path::PathBuf;

    fn plist() -> Option<PathBuf> {
        Some(dirs::home_dir()?.join("Library/LaunchAgents/com.remotekb.app.plist"))
    }

    pub fn is_enabled() -> bool {
        plist().is_some_and(|p| p.exists())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let path = plist().ok_or("folder rumah tidak ditemukan")?;
        if !enabled {
            return match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let exe = super::exe()?;
        let exe = xml_escape(&exe.display().to_string());
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>com.remotekb.app</string>
    <key>ProgramArguments</key>
    <array><string>{exe}</string><string>--hidden</string></array>
    <key>RunAtLoad</key><true/>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
        );
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&path, body).map_err(|e| e.to_string())
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs;
    use std::path::PathBuf;

    fn entry() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("autostart/remotekb.desktop"))
    }

    pub fn is_enabled() -> bool {
        entry().is_some_and(|p| p.exists())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let path = entry().ok_or("folder konfigurasi tidak ditemukan")?;
        if !enabled {
            return match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let exe = super::exe()?;
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=RemoteKB\nComment=Remote keyboard & trackpad server\n\
             Exec=\"{}\" --hidden\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&path, body).map_err(|e| e.to_string())
    }
}

pub use imp::{is_enabled, set};
