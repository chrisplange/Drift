//! Whether the computer has a touchpad.

/// Whether the computer is known to have no touchpad: scrolling is then always a mouse's,
/// however finely its wheel steps. Windows only (elsewhere, and until Windows has answered,
/// false). Asked once, off the calling thread; call it at startup to have the answer early.
pub fn no_touchpad() -> bool {
    #[cfg(windows)]
    {
        use std::sync::{Once, OnceLock};
        static ASK: Once = Once::new();
        static NONE: OnceLock<bool> = OnceLock::new();
        ASK.call_once(|| {
            let asked = std::thread::Builder::new()
                .name("touchpad".into())
                .spawn(|| NONE.set(none_listed()));
            if let Err(e) = asked {
                log::warn!("couldn't ask about touchpads: {e}");
            }
        });
        NONE.get().copied().unwrap_or(false)
    }
    #[cfg(not(windows))]
    false
}

/// Whether Windows' list of input devices has no touchpad (HID usage page 0D, usage 05: what
/// every precision touchpad is). It keeps devices that were unplugged, so this errs towards
/// there being one.
#[cfg(windows)]
fn none_listed() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let reg = std::path::Path::new(&root).join("System32").join("reg.exe");
    let found = Command::new(reg)
        .args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Enum\HID",
            "/s",
            "/d",
            "/f",
            "HID_DEVICE_UP:000D_U:0005",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match found {
        // It fails with nothing found, but says so; a real failure says nothing.
        Ok(out) => {
            let none = out.status.code() == Some(1) && !out.stdout.is_empty();
            log::info!("touchpad: {}", if none { "none" } else { "may have one" });
            none
        }
        Err(e) => {
            log::warn!("couldn't ask about touchpads: {e}");
            false
        }
    }
}
