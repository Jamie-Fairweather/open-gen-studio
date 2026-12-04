//! Windows 11 Snap Layouts for the frameless window's own maximize button.
//!
//! Windows shows the Snap Layouts flyout when the pointer rests on a window's maximize
//! button, but only for a button it can see in the non-client area. Ours is HTML inside the
//! WebView, so Windows never offers it. Win+Z opens the same flyout for the focused window,
//! so the titlebar asks for it after the pointer rests on the button (SHELL-20).

/// First Windows 11 build. Earlier builds have no Snap Layouts, and Win+Z does something
/// else there (or nothing), so it is never sent.
const FIRST_WINDOWS_11_BUILD: u32 = 22000;

/// Whether Windows `build` has Snap Layouts.
#[cfg_attr(not(windows), allow(dead_code))]
fn has_snap_layouts(build: u32) -> bool {
    build >= FIRST_WINDOWS_11_BUILD
}

/// Open the Snap Layouts flyout for `window` by pressing Win+Z for it. Does nothing off
/// Windows, before Windows 11, or when `window` is not the foreground window (the keys
/// would then snap some other app).
///
/// # Errors
/// When the window handle can't be read or Windows refuses the key presses.
pub(crate) fn show(window: &tauri::WebviewWindow) -> Result<(), String> {
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        win::show_for(hwnd.0 as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(())
    }
}

#[cfg(windows)]
mod win {
    use super::has_snap_layouts;
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_LWIN, VK_Z,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    /// The real Windows build number. `RtlGetVersion` isn't subject to the manifest-based
    /// version lie `GetVersionExW` tells.
    fn windows_build() -> Option<u32> {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a live local with its size field set, as the call requires.
        unsafe { RtlGetVersion(&mut info) }
            .is_ok()
            .then_some(info.dwBuildNumber)
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Press Win+Z when `hwnd` (a raw window handle) is the foreground window on Windows 11.
    pub(super) fn show_for(hwnd: isize) -> Result<(), String> {
        if !windows_build().is_some_and(has_snap_layouts) {
            return Ok(());
        }
        // SAFETY: no arguments; returns a handle (possibly null) that is only compared.
        if unsafe { GetForegroundWindow() }.0 as isize != hwnd {
            return Ok(());
        }
        let inputs = [
            key(VK_LWIN, false),
            key(VK_Z, false),
            key(VK_Z, true),
            key(VK_LWIN, true),
        ];
        // SAFETY: `inputs` is a live local array of keyboard inputs; the size is `INPUT`'s.
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err("Windows didn't accept the Snap Layouts shortcut".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_layouts_start_with_windows_11() {
        // Windows 10 22H2 is build 19045; Windows 11 21H2 is 22000.
        assert!(!has_snap_layouts(19045));
        assert!(!has_snap_layouts(21999));
        assert!(has_snap_layouts(22000));
        assert!(has_snap_layouts(26100));
    }
}
