use crate::models::ControlSettings;
use crate::security::permissions::SafetyGuard;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
fn launch_windows_app(executable: &str, args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    Command::new("cmd")
        .args(["/C", "start", "", executable])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch {executable}: {e}"))?;
    Ok(format!("Launched {executable}."))
}

#[cfg(not(windows))]
fn find_first_linux_bin(candidates: &[&str]) -> Option<String> {
    for bin in candidates {
        if let Ok(out) = Command::new("which").arg(bin).output() {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn resolve_known_app(query: &str) -> Option<(&'static str, &'static str)> {
    let q = query.trim().to_lowercase();
    if q.contains("chrome") {
        return Some(("chrome", "chrome.exe"));
    }
    if q.contains("edge") || q.contains("msedge") {
        return Some(("msedge", "msedge.exe"));
    }
    if q.contains("firefox") {
        return Some(("firefox", "firefox.exe"));
    }
    if q.contains("vs code") || q.contains("vscode") || q == "code" {
        return Some(("code", "code"));
    }
    if q.contains("figma") {
        return Some(("figma", "Figma.exe"));
    }
    if q.contains("terminal")
        || q == "cmd"
        || q.contains("command prompt")
        || q.contains("gnome-terminal")
        || q.contains("konsole")
    {
        return Some(("terminal", "wt.exe"));
    }
    if q.contains("explorer") || q.contains("file explorer") || q == "files" || q == "nautilus" {
        return Some(("explorer", "explorer.exe"));
    }
    if q.contains("calculator") || q == "calc" {
        return Some(("calc", "calc.exe"));
    }
    if q.contains("notepad")
        || q.contains("text editor")
        || q.contains("gnome-text-editor")
        || q == "editor"
        || q == "gedit"
    {
        return Some(("notepad", "notepad.exe"));
    }
    None
}

fn ensure_app_permitted(
    app_query: &str,
    canonical: &str,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<(), String> {
    let q_lower = app_query.trim().to_lowercase();
    if control
        .blocked_apps
        .iter()
        .any(|b| q_lower == b.to_lowercase() || q_lower.contains(&b.to_lowercase()))
    {
        return Err(format!(
            "Application '{app_query}' is blocked by Computer Control safety permissions."
        ));
    }
    guard.validate_app_allowed(canonical, control)
}

pub fn open_application(
    app_query: &str,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    let (canonical, executable) = resolve_known_app(app_query).ok_or_else(|| {
        format!("Unrecognized application '{app_query}'. Add or launch via explicit safe allowlist.")
    })?;

    ensure_app_permitted(app_query, canonical, control, guard)?;

    // Always check running windows/processes first before launching another instance
    if switch_to_known_app(canonical).is_ok() {
        return Ok(format!("Switched to your open {canonical} window."));
    }

    #[cfg(windows)]
    {
        if canonical == "figma" {
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                let exe = PathBuf::from(local).join("Figma").join("Figma.exe");
                if exe.exists() {
                    return launch_windows_app(&exe.to_string_lossy(), &[]);
                }
            }
            if launch_windows_app(executable, &[]).is_ok() {
                return Ok("Launched Figma.".into());
            }
            return open_website("https://www.figma.com", guard);
        }
        if canonical == "terminal" {
            if launch_windows_app("wt.exe", &[]).is_ok() {
                return Ok("Opened Windows Terminal.".into());
            }
            return launch_windows_app("cmd.exe", &[]);
        }
        launch_windows_app(executable, &[])
    }

    #[cfg(not(windows))]
    {
        let _ = executable;
        let candidates: &[&str] = match canonical {
            "chrome" => &["google-chrome", "chromium", "chromium-browser"],
            "msedge" => &["microsoft-edge"],
            "firefox" => &["firefox"],
            "code" => &["code"],
            "figma" => &["figma-linux", "figma"],
            "terminal" => &[
                "gnome-terminal",
                "konsole",
                "xfce4-terminal",
                "kitty",
                "alacritty",
                "tilix",
                "x-terminal-emulator",
                "xterm",
            ],
            "explorer" => &["nautilus", "dolphin", "thunar", "nemo", "xdg-open"],
            "calc" => &["gnome-calculator", "kcalc", "xcalc"],
            "notepad" => &[
                "gnome-text-editor",
                "gedit",
                "mousepad",
                "kate",
                "xed",
                "pluma",
            ],
            _ => &[],
        };

        if let Some(bin_path) = find_first_linux_bin(candidates) {
            let mut cmd = Command::new(&bin_path);
            if bin_path.ends_with("xdg-open") {
                if let Some(home) = std::env::var_os("HOME") {
                    cmd.arg(home);
                }
            }
            cmd.spawn()
                .map_err(|e| format!("Failed to launch {canonical} ({bin_path}): {e}"))?;
            Ok(format!("Opened {canonical}."))
        } else if canonical == "figma" {
            open_website("https://www.figma.com", guard)
        } else if canonical == "notepad" {
            // Last-resort fallback via desktop MIME handler for text/plain
            let tmp = std::env::temp_dir().join("skydesk_note.txt");
            if !tmp.exists() {
                let _ = std::fs::write(&tmp, "");
            }
            Command::new("xdg-open")
                .arg(&tmp)
                .spawn()
                .map_err(|e| format!("No text editor found and xdg-open failed: {e}"))?;
            Ok("Opened default text editor.".into())
        } else {
            Err(format!("No installed binary found on Linux for '{canonical}'."))
        }
    }
}

pub fn open_website(url: &str, guard: &SafetyGuard) -> Result<String, String> {
    let valid = guard.validate_url(url)?;
    #[cfg(windows)]
    {
        launch_windows_app(&valid, &[])
    }
    #[cfg(not(windows))]
    {
        // Opening via running browser binary opens a new tab in the existing browser window
        if let Some(browser) = find_first_linux_bin(&[
            "google-chrome",
            "chromium",
            "chromium-browser",
            "firefox",
            "microsoft-edge",
        ]) {
            if Command::new(&browser).arg(&valid).spawn().is_ok() {
                return Ok(format!("Opened {valid} in a new browser tab."));
            }
        }
        Command::new("xdg-open")
            .arg(&valid)
            .spawn()
            .map_err(|e| format!("Failed to open {valid}: {e}"))?;
        Ok(format!("Opened {valid} in your browser."))
    }
}

pub fn open_website_in_browser(
    url: &str,
    browser_query: &str,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    let valid = guard.validate_url(url)?;
    let (canonical, executable) = resolve_known_app(browser_query)
        .ok_or_else(|| format!("Unrecognized browser '{browser_query}'"))?;
    guard.validate_app_allowed(canonical, control)?;

    #[cfg(windows)]
    {
        launch_windows_app(executable, &[&valid])?;
        Ok(format!("Opened {valid} in {canonical}."))
    }
    #[cfg(not(windows))]
    {
        let _ = executable;
        let candidates: &[&str] = match canonical {
            "chrome" => &["google-chrome", "chromium", "chromium-browser"],
            "msedge" => &["microsoft-edge"],
            "firefox" => &["firefox"],
            _ => return open_website(&valid, guard),
        };
        let bin = find_first_linux_bin(candidates)
            .ok_or_else(|| format!("Browser '{canonical}' is not installed on Linux."))?;
        Command::new(&bin)
            .arg(&valid)
            .spawn()
            .map_err(|e| format!("Failed to open {valid} in {canonical}: {e}"))?;
        Ok(format!("Opened {valid} in {canonical}."))
    }
}

/// Focuses an existing window for a canonical app name (`chrome`, `firefox`, `msedge`, `notepad`, `code`).
pub fn switch_to_known_app(canonical: &str) -> Result<&'static str, String> {
    let queries: &[&str] = match canonical {
        "chrome" => &["google-chrome", "chrome", "chromium"],
        "firefox" => &["firefox"],
        "msedge" => &["microsoft-edge", "msedge", "edge"],
        "notepad" => &[
            "gnome-text-editor",
            "org.gnome.texteditor",
            "text editor",
            "gedit",
            "mousepad",
            "kate",
            "notepad",
        ],
        "code" => &["visual studio code", "code"],
        "figma" => &["figma"],
        "terminal" => &[
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "windows terminal",
            "terminal",
            "kitty",
            "alacritty",
        ],
        "calc" => &["calculator", "gnome-calculator", "kcalc"],
        "explorer" => &["org.gnome.nautilus", "file explorer", "nautilus", "dolphin", "files"],
        _ => return Err(format!("No window aliases for '{canonical}'.")),
    };
    for q in queries {
        if switch_window_by_title(q).is_ok() {
            let label = match canonical {
                "chrome" => "chrome",
                "firefox" => "firefox",
                "msedge" => "msedge",
                "notepad" => "notepad",
                "code" => "code",
                _ => "app",
            };
            return Ok(label);
        }
    }
    Err(format!("No open window found for {canonical}."))
}

/// Focuses an existing app/browser window and opens a new tab (`Ctrl+T`) in the SAME window,
/// optionally navigating to `url` (for browsers). If the app is not open yet, launches it.
pub fn open_new_tab_in_app(
    app: Option<&str>,
    url: Option<&str>,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    if let Some(app_query) = app {
        if !app_query.eq_ignore_ascii_case("browser") {
            let (canonical, _) = resolve_known_app(app_query)
                .ok_or_else(|| format!("Unrecognized application '{app_query}'"))?;
            ensure_app_permitted(app_query, canonical, control, guard)?;

            if switch_to_known_app(canonical).is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(120));
                crate::windows_native::input::send_shortcut("Ctrl+T")?;
                if let Some(raw_url) = url {
                    let valid = guard.validate_url(raw_url)?;
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    crate::windows_native::input::type_text(&valid)?;
                    crate::windows_native::input::send_shortcut("Return")?;
                    return Ok(format!(
                        "Opened a new tab in {canonical} and navigated to {valid}."
                    ));
                }
                return Ok(format!("Opened a new tab in {canonical}."));
            }

            if let Some(raw_url) = url {
                return open_website_in_browser(raw_url, canonical, control, guard);
            }
            return open_application(canonical, control, guard);
        }
    }

    let focused_app = switch_to_known_app("chrome")
        .or_else(|_| switch_to_known_app("firefox"))
        .or_else(|_| switch_to_known_app("msedge"))
        .or_else(|_| switch_to_known_app("notepad"));

    if let Ok(app_name) = focused_app {
        std::thread::sleep(std::time::Duration::from_millis(120));
        crate::windows_native::input::send_shortcut("Ctrl+T")?;
        if let Some(raw_url) = url {
            let valid = guard.validate_url(raw_url)?;
            std::thread::sleep(std::time::Duration::from_millis(120));
            crate::windows_native::input::type_text(&valid)?;
            crate::windows_native::input::send_shortcut("Return")?;
            return Ok(format!(
                "Opened new tab in {app_name} and navigated to {valid}."
            ));
        }
        return Ok(format!("Opened a new tab in {app_name}."));
    }

    if let Some(raw_url) = url {
        return open_website(raw_url, guard);
    }
    open_application("chrome", control, guard)
}

/// Focuses an existing browser window and opens a new tab (`Ctrl+T`) in the SAME window,
/// optionally navigating to `url`. Falls back to `open_website` / launching Chrome if none is open.
pub fn open_new_browser_tab(
    url: Option<&str>,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    open_new_tab_in_app(None, url, control, guard)
}

pub fn close_application(
    app_query: &str,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    let (canonical, executable) = resolve_known_app(app_query)
        .ok_or_else(|| format!("Cannot close unrecognized app '{app_query}'"))?;
    ensure_app_permitted(app_query, canonical, control, guard)?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let image = if executable.ends_with(".exe") {
            executable.to_string()
        } else {
            format!("{executable}.exe")
        };
        Command::new("taskkill")
            .args(["/IM", &image])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to close {image}: {e}"))?;
        Ok(format!("Requested graceful close for {canonical}."))
    }
    #[cfg(not(windows))]
    {
        let proc_name = match canonical {
            "chrome" => "chrome",
            "msedge" => "msedge",
            "firefox" => "firefox",
            "code" => "code",
            "figma" => "figma",
            "terminal" => "gnome-terminal",
            "calc" => "gnome-calculator",
            "notepad" => "gnome-text-editor",
            _ => executable,
        };
        let _ = Command::new("pkill").args(["-TERM", "-f", proc_name]).status();
        Ok(format!("Requested graceful close for {canonical}."))
    }
}

pub fn switch_window_by_title(title_query: &str) -> Result<String, String> {
    let needle = title_query.trim().to_lowercase();
    if needle.is_empty() {
        return Err("Specify a window title to switch to".into());
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
            SetForegroundWindow, ShowWindow, SW_RESTORE,
        };

        struct Target {
            needle: String,
            found: Option<(HWND, String)>,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = OsString::from_wide(&buf[..copied as usize])
                .to_string_lossy()
                .to_string();
            let t = &mut *(lparam.0 as *mut Target);
            if title.to_lowercase().contains(&t.needle) {
                t.found = Some((hwnd, title));
                return BOOL(0);
            }
            BOOL(1)
        }

        let mut target = Target {
            needle,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut target as *mut _ as isize));
            if let Some((hwnd, title)) = target.found {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
                return Ok(format!("Switched focus to window '{title}'."));
            }
        }
        Err(format!("No visible window matching '{title_query}' was found."))
    }
    #[cfg(not(windows))]
    {
        if Command::new("wmctrl")
            .args(["-a", title_query.trim()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Switched focus to window matching '{title_query}'."));
        }
        if let Ok(out) = Command::new("xdotool")
            .args(["search", "--name", title_query.trim()])
            .output()
        {
            let first_id = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if !first_id.is_empty()
                && Command::new("xdotool")
                    .args(["windowactivate", &first_id])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
            {
                return Ok(format!("Switched focus to window matching '{title_query}'."));
            }
        }
        // Pure X11 _NET_ACTIVE_WINDOW fallback via xprop + XSendEvent
        if let Some(win_id) = find_x11_window_id_by_title(&needle) {
            if activate_x11_window(win_id) {
                return Ok(format!("Switched focus to window matching '{title_query}'."));
            }
        }
        Err(format!("No visible window matching '{title_query}' was found."))
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
fn find_x11_window_id_by_title(needle: &str) -> Option<u64> {
    let out = Command::new("xprop")
        .args(["-root", "_NET_CLIENT_LIST"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let list_part = text.split('#').nth(1)?;
    for raw_id in list_part.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let name_out = Command::new("xprop")
            .args(["-id", raw_id, "_NET_WM_NAME", "WM_NAME", "WM_CLASS"])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&name_out.stdout).to_lowercase();
        if s.contains(needle) {
            let hex_str = raw_id.trim_start_matches("0x");
            if let Ok(id) = u64::from_str_radix(hex_str, 16) {
                return Some(id);
            }
        }
    }
    None
}

#[cfg(all(not(windows), target_os = "linux"))]
fn activate_x11_window(win_id: u64) -> bool {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_long, c_ulong};

    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XClientMessageEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut Display,
        window: c_ulong,
        message_type: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }

        extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> c_ulong;
        fn XInternAtom(display: *mut Display, atom_name: *const c_char, only_if_exists: c_int) -> c_ulong;
        fn XSendEvent(
            display: *mut Display,
            w: c_ulong,
            propagate: c_int,
            event_mask: c_long,
            event_send: *mut XClientMessageEvent,
        ) -> c_int;
        fn XMapRaised(display: *mut Display, w: c_ulong) -> c_int;
        fn XRaiseWindow(display: *mut Display, w: c_ulong) -> c_int;
        fn XSetInputFocus(display: *mut Display, focus: c_ulong, revert_to: c_int, time: c_ulong) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
    }

    let Ok(atom_name) = CString::new("_NET_ACTIVE_WINDOW") else {
        return false;
    };
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let root = XDefaultRootWindow(d);
        let atom = XInternAtom(d, atom_name.as_ptr(), 0);
        let mut ev = XClientMessageEvent {
            type_: 33, // ClientMessage
            serial: 0,
            send_event: 1,
            display: d,
            window: win_id as c_ulong,
            message_type: atom,
            format: 32,
            data: [2, 0, 0, 0, 0], // source=2 (pager/user tool) avoids passive focus-stealing lock
        };
        let mask: c_long = (1 << 19) | (1 << 20); // SubstructureNotifyMask | SubstructureRedirectMask
        let res = XSendEvent(d, root, 0, mask, &mut ev);
        XMapRaised(d, win_id as c_ulong);
        XRaiseWindow(d, win_id as c_ulong);
        XSetInputFocus(d, win_id as c_ulong, 1, 0);
        XFlush(d);
        XCloseDisplay(d);
        res != 0
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
fn close_x11_window(win_id: u64) -> bool {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_long, c_ulong};

    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XClientMessageEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut Display,
        window: c_ulong,
        message_type: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }

    extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> c_ulong;
        fn XInternAtom(display: *mut Display, atom_name: *const c_char, only_if_exists: c_int) -> c_ulong;
        fn XSendEvent(
            display: *mut Display,
            w: c_ulong,
            propagate: c_int,
            event_mask: c_long,
            event_send: *mut XClientMessageEvent,
        ) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
    }

    let Ok(atom_name) = CString::new("_NET_CLOSE_WINDOW") else {
        return false;
    };
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let root = XDefaultRootWindow(d);
        let atom = XInternAtom(d, atom_name.as_ptr(), 0);
        let mut ev = XClientMessageEvent {
            type_: 33, // ClientMessage
            serial: 0,
            send_event: 1,
            display: d,
            window: win_id as c_ulong,
            message_type: atom,
            format: 32,
            data: [0, 2, 0, 0, 0],
        };
        let mask: c_long = (1 << 19) | (1 << 20);
        let res = XSendEvent(d, root, 0, mask, &mut ev);
        XFlush(d);
        XCloseDisplay(d);
        res != 0
    }
}

/// Closes a visible window matching a filename, folder name, or app title (e.g. `messi.jpg`, `Software`, `notepad`).
pub fn close_window_by_title(title_query: &str) -> Result<String, String> {
    let needle = title_query.trim().to_lowercase();
    if needle.is_empty() {
        return Err("Specify a window or file name to close.".into());
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, PostMessageW,
            WM_CLOSE,
        };

        struct Target {
            needle: String,
            found: Option<(HWND, String)>,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = OsString::from_wide(&buf[..copied as usize])
                .to_string_lossy()
                .to_string();
            let t = &mut *(lparam.0 as *mut Target);
            if title.to_lowercase().contains(&t.needle) {
                t.found = Some((hwnd, title));
                return BOOL(0);
            }
            BOOL(1)
        }

        let mut target = Target {
            needle,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut target as *mut _ as isize));
            if let Some((hwnd, title)) = target.found {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return Ok(format!("Closed window '{title}'."));
            }
        }
        Err(format!("No open window matching '{title_query}' was found."))
    }
    #[cfg(not(windows))]
    {
        if Command::new("wmctrl")
            .args(["-c", title_query.trim()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Closed window matching '{title_query}'."));
        }
        if let Some(win_id) = find_x11_window_id_by_title(&needle) {
            if close_x11_window(win_id) {
                return Ok(format!("Closed window matching '{title_query}'."));
            }
        }
        Err(format!("No open window matching '{title_query}' was found."))
    }
}

/// Opens the default running browser (bringing it to foreground) or launches the system default browser.
pub fn open_default_browser(control: &ControlSettings, guard: &SafetyGuard) -> Result<String, String> {
    for candidate in ["chrome", "firefox", "msedge"] {
        if switch_to_known_app(candidate).is_ok() {
            return Ok(format!("Activated your open {candidate} browser window."));
        }
    }
    #[cfg(not(windows))]
    {
        if find_first_linux_bin(&["google-chrome", "chromium", "chromium-browser"]).is_some() {
            return open_application("chrome", control, guard);
        }
        if find_first_linux_bin(&["firefox"]).is_some() {
            return open_application("firefox", control, guard);
        }
    }
    open_application("chrome", control, guard).or_else(|_| open_application("firefox", control, guard))
}

#[cfg(all(not(windows), target_os = "linux"))]
fn find_top_external_x11_window(nth_external: usize) -> Option<(u64, String)> {
    let out = Command::new("xprop")
        .args(["-root", "_NET_CLIENT_LIST_STACKING"])
        .output()
        .ok()
        .filter(|o| String::from_utf8_lossy(&o.stdout).contains('#'))
        .or_else(|| {
            Command::new("xprop")
                .args(["-root", "_NET_CLIENT_LIST"])
                .output()
                .ok()
        })?;
    let text = String::from_utf8_lossy(&out.stdout);
    let list_part = text.split('#').nth(1)?;
    let mut seen_external = 0usize;
    for raw_id in list_part
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .rev()
    {
        let info = Command::new("xprop")
            .args(["-id", raw_id, "_NET_WM_NAME", "WM_NAME", "WM_CLASS", "_NET_WM_WINDOW_TYPE"])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&info.stdout);
        let lower = s.to_lowercase();
        if lower.contains("window_type_desktop")
            || lower.contains("window_type_dock")
            || lower.contains("skydesk")
        {
            continue;
        }
        let hex_str = raw_id.trim_start_matches("0x");
        let Ok(id) = u64::from_str_radix(hex_str, 16) else {
            continue;
        };
        let title = s
            .lines()
            .find_map(|line| {
                let idx = line.find('=')?;
                let val = line[idx + 1..].trim().trim_matches('"');
                if val.is_empty() || val.contains("not found") {
                    None
                } else {
                    Some(val.to_string())
                }
            })
            .unwrap_or_else(|| "application".into());
        if seen_external == nth_external {
            return Some((id, title));
        }
        seen_external += 1;
    }
    None
}

#[cfg(all(not(windows), target_os = "linux"))]
fn x11_iconify_window(win_id: u64) -> bool {
    use std::os::raw::{c_char, c_int, c_ulong};
    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }
    extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultScreen(display: *mut Display) -> c_int;
        fn XIconifyWindow(display: *mut Display, w: c_ulong, screen_number: c_int) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
    }
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let scr = XDefaultScreen(d);
        let res = XIconifyWindow(d, win_id as c_ulong, scr);
        XFlush(d);
        XCloseDisplay(d);
        res != 0
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
fn x11_maximize_window(win_id: u64) -> bool {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_long, c_ulong};
    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XClientMessageEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut Display,
        window: c_ulong,
        message_type: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }
    extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> c_ulong;
        fn XInternAtom(display: *mut Display, atom_name: *const c_char, only_if_exists: c_int) -> c_ulong;
        fn XSendEvent(
            display: *mut Display,
            w: c_ulong,
            propagate: c_int,
            event_mask: c_long,
            event_send: *mut XClientMessageEvent,
        ) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
    }
    let (Ok(state_atom), Ok(horz_atom), Ok(vert_atom)) = (
        CString::new("_NET_WM_STATE"),
        CString::new("_NET_WM_STATE_MAXIMIZED_HORZ"),
        CString::new("_NET_WM_STATE_MAXIMIZED_VERT"),
    ) else {
        return false;
    };
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let root = XDefaultRootWindow(d);
        let wm_state = XInternAtom(d, state_atom.as_ptr(), 0);
        let max_h = XInternAtom(d, horz_atom.as_ptr(), 0);
        let max_v = XInternAtom(d, vert_atom.as_ptr(), 0);
        let mut ev = XClientMessageEvent {
            type_: 33,
            serial: 0,
            send_event: 1,
            display: d,
            window: win_id as c_ulong,
            message_type: wm_state,
            format: 32,
            data: [1, max_h as c_long, max_v as c_long, 2, 0], // _NET_WM_STATE_ADD = 1
        };
        let mask: c_long = (1 << 19) | (1 << 20);
        let res = XSendEvent(d, root, 0, mask, &mut ev);
        XFlush(d);
        XCloseDisplay(d);
        res != 0
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
fn x11_show_desktop() -> bool {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_long, c_ulong};
    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XClientMessageEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut Display,
        window: c_ulong,
        message_type: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }
    extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> c_ulong;
        fn XInternAtom(display: *mut Display, atom_name: *const c_char, only_if_exists: c_int) -> c_ulong;
        fn XSendEvent(
            display: *mut Display,
            w: c_ulong,
            propagate: c_int,
            event_mask: c_long,
            event_send: *mut XClientMessageEvent,
        ) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
    }
    let Ok(atom_name) = CString::new("_NET_SHOWING_DESKTOP") else {
        return false;
    };
    unsafe {
        let d = XOpenDisplay(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let root = XDefaultRootWindow(d);
        let atom = XInternAtom(d, atom_name.as_ptr(), 0);
        let mut ev = XClientMessageEvent {
            type_: 33,
            serial: 0,
            send_event: 1,
            display: d,
            window: root,
            message_type: atom,
            format: 32,
            data: [1, 0, 0, 0, 0],
        };
        let mask: c_long = (1 << 19) | (1 << 20);
        let res = XSendEvent(d, root, 0, mask, &mut ev);
        XFlush(d);
        XCloseDisplay(d);
        res != 0
    }
}

#[cfg(windows)]
fn find_top_external_hwnd() -> Option<(windows::Win32::Foundation::HWND, String)> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    };

    struct State {
        found: Option<(HWND, String)>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = OsString::from_wide(&buf[..copied as usize])
            .to_string_lossy()
            .trim()
            .to_string();
        let lower = title.to_lowercase();
        if title.is_empty() || lower.contains("skydesk") || title == "Program Manager" {
            return BOOL(1);
        }
        let st = &mut *(lparam.0 as *mut State);
        st.found = Some((hwnd, title));
        BOOL(0)
    }
    let mut state = State { found: None };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut state as *mut _ as isize));
    }
    state.found
}

pub fn focus_active_external_window() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
        if let Some((hwnd, title)) = find_top_external_hwnd() {
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
            }
            return Ok(format!("Focused '{title}'."));
        }
        Err("No active application window found.".into())
    }
    #[cfg(not(windows))]
    {
        if let Some((win_id, title)) = find_top_external_x11_window(0) {
            if activate_x11_window(win_id) {
                return Ok(format!("Focused '{title}'."));
            }
        }
        Err("No active application window found.".into())
    }
}

pub fn switch_to_previous_application() -> Result<String, String> {
    #[cfg(not(windows))]
    {
        if let Some((win_id, title)) = find_top_external_x11_window(1).or_else(|| find_top_external_x11_window(0)) {
            if activate_x11_window(win_id) {
                return Ok(format!("Switched to previous application '{title}'."));
            }
        }
    }
    crate::windows_native::input::send_shortcut("Alt+Tab")?;
    Ok("Switched to previous application.".into())
}

pub fn minimize_active_window() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MINIMIZE};
        let (hwnd, title) = find_top_external_hwnd()
            .ok_or_else(|| "No active application window to minimize.".to_string())?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
        Ok(format!("Minimized '{title}'."))
    }
    #[cfg(not(windows))]
    {
        let (win_id, title) = find_top_external_x11_window(0)
            .ok_or_else(|| "No active application window to minimize.".to_string())?;
        if x11_iconify_window(win_id) {
            return Ok(format!("Minimized '{title}'."));
        }
        Err(format!("Could not minimize '{title}'."))
    }
}

pub fn maximize_active_window() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_MAXIMIZE};
        let (hwnd, title) = find_top_external_hwnd()
            .ok_or_else(|| "No active application window to maximize.".to_string())?;
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
        Ok(format!("Maximized '{title}'."))
    }
    #[cfg(not(windows))]
    {
        let (win_id, title) = find_top_external_x11_window(0)
            .ok_or_else(|| "No active application window to maximize.".to_string())?;
        let _ = activate_x11_window(win_id);
        if x11_maximize_window(win_id) {
            return Ok(format!("Maximized '{title}'."));
        }
        Err(format!("Could not maximize '{title}'."))
    }
}

pub fn close_active_window() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        let (hwnd, title) = find_top_external_hwnd()
            .ok_or_else(|| "No active application window to close.".to_string())?;
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        Ok(format!("Closed '{title}'."))
    }
    #[cfg(not(windows))]
    {
        let (win_id, title) = find_top_external_x11_window(0)
            .ok_or_else(|| "No active application window to close.".to_string())?;
        if close_x11_window(win_id) {
            return Ok(format!("Closed '{title}'."));
        }
        Err(format!("Could not close '{title}'."))
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
fn x11_minimize_non_skydesk_windows() -> bool {
    let Ok(out) = Command::new("xprop")
        .args(["-root", "_NET_CLIENT_LIST"])
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(list_part) = text.split('#').nth(1) else {
        return false;
    };
    let mut minimized_any = false;
    for raw_id in list_part.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let Ok(info) = Command::new("xprop")
            .args(["-id", raw_id, "_NET_WM_NAME", "WM_NAME", "WM_CLASS", "_NET_WM_WINDOW_TYPE"])
            .output()
        else {
            continue;
        };
        let s = String::from_utf8_lossy(&info.stdout).to_lowercase();
        if s.contains("window_type_desktop")
            || s.contains("window_type_dock")
            || s.contains("skydesk")
        {
            continue;
        }
        let hex_str = raw_id.trim_start_matches("0x");
        if let Ok(id) = u64::from_str_radix(hex_str, 16) {
            if x11_iconify_window(id) {
                minimized_any = true;
            }
        }
    }
    minimized_any
}

#[cfg(windows)]
fn win_minimize_non_skydesk_windows() -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, ShowWindow,
        SW_MINIMIZE,
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = OsString::from_wide(&buf[..copied as usize])
            .to_string_lossy()
            .trim()
            .to_string();
        let lower = title.to_lowercase();
        if title.is_empty()
            || lower.contains("skydesk")
            || title == "Program Manager"
            || lower.contains("taskbar")
        {
            return BOOL(1);
        }
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
        let count_ptr = &mut *(lparam.0 as *mut usize);
        *count_ptr += 1;
        BOOL(1)
    }

    let mut minimized = 0usize;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut minimized as *mut _ as isize));
    }
    minimized > 0
}

pub fn show_desktop() -> Result<String, String> {
    #[cfg(windows)]
    {
        if win_minimize_non_skydesk_windows() {
            std::thread::sleep(std::time::Duration::from_millis(320));
            return Ok("Uncovered Windows desktop while keeping SKYDESK open.".into());
        }
        crate::windows_native::input::send_shortcut("Win+D")?;
        std::thread::sleep(std::time::Duration::from_millis(320));
        return Ok("Showing desktop (minimized windows).".into());
    }
    #[cfg(not(windows))]
    {
        if x11_minimize_non_skydesk_windows() {
            std::thread::sleep(std::time::Duration::from_millis(320));
            return Ok("Uncovered desktop while keeping SKYDESK open.".into());
        }
        if x11_show_desktop() {
            std::thread::sleep(std::time::Duration::from_millis(320));
            return Ok("Showing desktop (minimized windows).".into());
        }
        if Command::new("wmctrl")
            .args(["-k", "on"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            std::thread::sleep(std::time::Duration::from_millis(320));
            return Ok("Showing desktop via wmctrl.".into());
        }
        crate::windows_native::input::send_shortcut("Super+D")?;
        std::thread::sleep(std::time::Duration::from_millis(320));
        Ok("Showing desktop.".into())
    }
}

/// Safely lists item names (folders and files) in the user's Desktop directory without reading file contents.
pub fn list_desktop_item_names(max_items: usize) -> Vec<String> {
    let Ok(home) = user_home_dir() else {
        return Vec::new();
    };
    let desktop = home.join("Desktop");
    let Ok(entries) = std::fs::read_dir(&desktop) else {
        return Vec::new();
    };
    let guard = SafetyGuard::new();
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if guard.validate_resolved_path(&p).is_err() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let kind = if p.is_dir() { "Folder" } else { "File" };
        items.push(format!("[{kind}] {name}"));
    }
    items.sort();
    items.truncate(max_items);
    items
}

/// Focuses the active browser/app window (if SKYDESK Chat is currently focused) and sends a shortcut.
pub fn send_shortcut_to_external_window(combo: &str, prefer_browser: bool) -> Result<String, String> {
    if prefer_browser {
        let _ = switch_to_known_app("chrome")
            .or_else(|_| switch_to_known_app("firefox"))
            .or_else(|_| switch_to_known_app("msedge"))
            .or_else(|_| focus_active_external_window().map(|_| "external"));
    } else {
        let _ = focus_active_external_window();
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    crate::windows_native::input::send_shortcut(combo)?;
    Ok(format!("Executed shortcut {combo}."))
}

/// Searches Downloads for the newest file (optionally matching extension like `pdf`).
pub fn find_latest_downloaded_file(ext_filter: Option<&str>) -> Result<PathBuf, String> {
    let home = user_home_dir()?;
    let downloads = home.join("Downloads");
    if !downloads.is_dir() {
        return Err("Downloads folder does not exist.".into());
    }
    let ext_lower = ext_filter.map(|e| e.trim().trim_start_matches('.').to_lowercase());
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(&downloads)
        .map_err(|e| format!("Failed to read Downloads folder: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        if let Some(ref want_ext) = ext_lower {
            let matches_ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase() == *want_ext)
                .unwrap_or(false);
            if !matches_ext {
                continue;
            }
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, p));
        }
    }
    best.map(|(_, p)| p).ok_or_else(|| {
        if let Some(ext) = ext_filter {
            format!("No .{ext} files found in Downloads.")
        } else {
            "No files found in Downloads.".into()
        }
    })
}

/// Searches standard folders (or a given `location_hint`) for matching files/folders (case-insensitive).
pub fn find_matching_paths(query: &str, location_hint: Option<&str>, limit: usize) -> Vec<PathBuf> {
    let needle = query.trim().trim_matches('"').trim_matches('\'').to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut roots = Vec::new();
    if let Some(loc) = location_hint {
        if let Ok(dir) = resolve_location_dir(loc) {
            roots.push(dir);
        }
    }
    if roots.is_empty() {
        if let Ok(home) = user_home_dir() {
            for sub in ["Desktop", "Documents", "Downloads", "Personal Projects", "Projects"] {
                let p = home.join(sub);
                if p.exists() {
                    roots.push(p);
                }
            }
            roots.push(home);
        }
    }
    let mut out = Vec::new();
    for root in roots {
        if out.len() >= limit {
            break;
        }
        walk_matching_paths(&root, &needle, 0, 3, &mut out, limit);
    }
    out
}

fn walk_matching_paths(
    dir: &PathBuf,
    needle: &str,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<PathBuf>,
    limit: usize,
) {
    if depth > max_depth || out.len() >= limit {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if out.len() >= limit {
            break;
        }
        let p = entry.path();
        let guard = SafetyGuard::new();
        if guard.validate_resolved_path(&p).is_err() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if name == needle || name.contains(needle) {
            out.push(p.clone());
        }
        if p.is_dir() {
            walk_matching_paths(&p, needle, depth + 1, max_depth, out, limit);
        }
    }
}

/// Locates a project folder by name and opens it in VS Code cleanly.
pub fn open_folder_in_vscode(
    project_query: &str,
    location_hint: Option<&str>,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    guard.validate_app_allowed("code", control)?;
    let matches = find_matching_paths(project_query, location_hint, 5);
    let target_dir = matches
        .into_iter()
        .find(|p| p.is_dir())
        .ok_or_else(|| format!("Could not find project folder '{project_query}'."))?;

    guard.validate_safe_user_path(&target_dir.to_string_lossy())?;

    #[cfg(windows)]
    {
        let dir_str = target_dir.to_string_lossy().to_string();
        launch_windows_app("code", &[&dir_str])?;
    }
    #[cfg(not(windows))]
    {
        let bin = find_first_linux_bin(&["code"])
            .ok_or_else(|| "VS Code ('code') is not installed or on PATH.".to_string())?;
        Command::new(bin)
            .arg(&target_dir)
            .spawn()
            .map_err(|e| format!("Failed to open '{}' in VS Code: {e}", target_dir.display()))?;
    }
    Ok(format!("Opened '{}' in VS Code.", target_dir.display()))
}

/// Focuses (or launches) an application, optionally opens a new tab (`Ctrl+T`), and types text.
pub fn dictate_in_app(
    app_query: Option<&str>,
    text: &str,
    new_tab: bool,
    press_enter: bool,
    control: &ControlSettings,
    guard: &SafetyGuard,
) -> Result<String, String> {
    if !control.allow_keyboard {
        return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
    }

    if let Some(raw_app) = app_query {
        let (canonical, _) = resolve_known_app(raw_app)
            .ok_or_else(|| format!("Unrecognized application '{raw_app}'."))?;
        ensure_app_permitted(raw_app, canonical, control, guard)?;

        let was_open = switch_to_known_app(canonical).is_ok();
        if was_open {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if new_tab {
                crate::windows_native::input::send_shortcut("Ctrl+T")?;
                std::thread::sleep(std::time::Duration::from_millis(220));
            }
        } else {
            open_application(canonical, control, guard)?;
            let mut focused = false;
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(160));
                if switch_to_known_app(canonical).is_ok() {
                    focused = true;
                    break;
                }
            }
            if focused {
                std::thread::sleep(std::time::Duration::from_millis(220));
            } else {
                std::thread::sleep(std::time::Duration::from_millis(450));
            }
        }

        crate::windows_native::input::type_text(text)?;
        if press_enter {
            std::thread::sleep(std::time::Duration::from_millis(60));
            crate::windows_native::input::send_shortcut("Return")?;
        }
        return Ok(if new_tab && was_open {
            format!("Opened a new tab in {canonical} and typed '{text}'.")
        } else {
            format!("Focused {canonical} and typed '{text}'.")
        });
    }

    std::thread::sleep(std::time::Duration::from_millis(140));
    crate::windows_native::input::type_text(text)?;
    if press_enter {
        std::thread::sleep(std::time::Duration::from_millis(60));
        crate::windows_native::input::send_shortcut("Return")?;
    }
    Ok(format!("Typed '{text}'."))
}

fn user_home_dir() -> Result<PathBuf, String> {
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return Ok(PathBuf::from(home));
    }
    #[cfg(windows)]
    if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
    {
        return Ok(PathBuf::from(format!(
            "{}{}",
            drive.to_string_lossy(),
            path.to_string_lossy()
        )));
    }
    Err("Could not determine the user home directory.".into())
}

fn expand_home_prefix(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if let Ok(home) = user_home_dir() {
        if trimmed == "~" {
            return home;
        }
        if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
            return home.join(rest);
        }
        if let Some(rest) = trimmed
            .strip_prefix("$HOME/")
            .or_else(|| trimmed.strip_prefix("%USERPROFILE%\\"))
            .or_else(|| trimmed.strip_prefix("%USERPROFILE%/"))
        {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn resolve_location_dir(location: &str) -> Result<PathBuf, String> {
    let home = user_home_dir()?;
    let norm = location
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_lowercase();
    let cleaned = norm
        .trim_end_matches(" directory")
        .trim_end_matches(" folder")
        .trim();

    let known = match cleaned {
        "home" | "my home" | "user home" | "~" => Some(home.clone()),
        "desktop" | "my desktop" => Some(home.join("Desktop")),
        "documents" | "my documents" | "docs" => Some(home.join("Documents")),
        "downloads" | "download" | "my downloads" => Some(home.join("Downloads")),
        "pictures" | "my pictures" | "photos" | "images" => Some(home.join("Pictures")),
        "music" | "my music" => Some(home.join("Music")),
        "videos" | "my videos" | "movies" => Some(home.join("Videos")),
        _ => None,
    };
    if let Some(dir) = known {
        return Ok(dir);
    }

    // Drive letters: "D drive", "D:", "D:\", "C drive", etc.
    let drive_letter = if cleaned.len() == 2 && cleaned.ends_with(':') {
        cleaned.chars().next().filter(|c| c.is_ascii_alphabetic())
    } else if cleaned.len() == 1 && norm.contains("drive") {
        cleaned.chars().next().filter(|c| c.is_ascii_alphabetic())
    } else if let Some(prefix) = cleaned.strip_suffix(" drive") {
        let p = prefix.trim().trim_end_matches(':');
        if p.len() == 1 {
            p.chars().next().filter(|c| c.is_ascii_alphabetic())
        } else {
            None
        }
    } else {
        None
    };

    if let Some(letter) = drive_letter {
        let upper = letter.to_ascii_uppercase();
        let lower = letter.to_ascii_lowercase();
        #[cfg(windows)]
        {
            let drv = PathBuf::from(format!("{upper}:\\"));
            if drv.exists() {
                return Ok(drv);
            }
            return Err(format!("Drive {upper}:\\ is not mounted or available."));
        }
        #[cfg(not(windows))]
        {
            for candidate in [
                PathBuf::from(format!("/mnt/{lower}")),
                PathBuf::from(format!("/mnt/{upper}")),
            ] {
                if candidate.is_dir() {
                    return Ok(candidate);
                }
            }
            return Err(format!(
                "Drive {upper}: is a Windows drive and was not found mounted at /mnt/{lower} on Linux."
            ));
        }
    }
    let expanded = expand_home_prefix(location);
    if expanded.is_dir() {
        return Ok(expanded);
    }
    if let Some(found) = find_entry_case_insensitive(&home, cleaned) {
        if found.is_dir() {
            return Ok(found);
        }
    }
    Err(format!("Folder '{location}' does not exist."))
}

fn find_entry_case_insensitive(dir: &PathBuf, name_query: &str) -> Option<PathBuf> {
    let exact = dir.join(name_query);
    if exact.exists() {
        return Some(exact);
    }
    let needle = name_query.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut prefix_matches = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let fname = entry.file_name().to_string_lossy().to_string();
        let lower = fname.to_lowercase();
        if lower == needle {
            return Some(p);
        }
        if !needle.contains('.') {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if stem.to_lowercase() == needle {
                    prefix_matches.push(p);
                }
            }
        }
    }
    if prefix_matches.len() == 1 {
        return prefix_matches.into_iter().next();
    }
    None
}

/// Resolves a file or folder path across Windows and Linux, with case-insensitive matching
/// in standard folders (`Desktop`, `Home`, `Downloads`, `Documents`, `Pictures`, etc.).
/// Always validates the resolved path against OS system and protected secret boundaries.
pub fn resolve_user_path(raw_target: &str, location_hint: Option<&str>) -> Result<PathBuf, String> {
    let resolved = resolve_user_path_inner(raw_target, location_hint)?;
    SafetyGuard::new().validate_resolved_path(&resolved)?;
    Ok(resolved)
}

fn resolve_user_path_inner(raw_target: &str, location_hint: Option<&str>) -> Result<PathBuf, String> {
    let cleaned_raw = raw_target.trim().trim_matches('"').trim_matches('\'');
    if cleaned_raw.is_empty() {
        return Err("Specify a file or folder path.".into());
    }
    if cleaned_raw.contains("..") {
        return Err("Parent directory traversal ('..') is not allowed in path commands.".into());
    }
    SafetyGuard::new().validate_safe_user_path(cleaned_raw)?;
    if let Some(loc) = location_hint {
        SafetyGuard::new().validate_safe_user_path(loc)?;
    }

    let expanded = expand_home_prefix(cleaned_raw);
    if expanded.is_absolute() && expanded.exists() {
        return Ok(expanded);
    }
    if location_hint.is_none() {
        if let Ok(loc_dir) = resolve_location_dir(cleaned_raw) {
            if loc_dir.exists() {
                return Ok(loc_dir);
            }
        }
    }

    // Strip optional trailing type filler ("messi.jpg file" -> "messi.jpg", "Software folder" -> "Software")
    let stripped_filler = cleaned_raw
        .strip_suffix(" file")
        .or_else(|| cleaned_raw.strip_suffix(" folder"))
        .or_else(|| cleaned_raw.strip_suffix(" directory"))
        .or_else(|| cleaned_raw.strip_prefix("file "))
        .or_else(|| cleaned_raw.strip_prefix("folder "))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(loc) = location_hint {
        let base = resolve_location_dir(loc)?;
        if let Some(found) = find_entry_case_insensitive(&base, cleaned_raw) {
            return Ok(found);
        }
        if let Some(alt) = stripped_filler {
            if let Some(found) = find_entry_case_insensitive(&base, alt) {
                return Ok(found);
            }
        }
        return Err(format!(
            "Could not find '{}' inside {} ({}).",
            stripped_filler.unwrap_or(cleaned_raw),
            loc,
            base.display()
        ));
    }

    let direct = expand_home_prefix(cleaned_raw);
    if direct.exists() {
        return Ok(direct);
    }

    let home = user_home_dir()?;
    let candidates = [
        home.clone(),
        home.join("Desktop"),
        home.join("Downloads"),
        home.join("Documents"),
        home.join("Pictures"),
        home.join("Videos"),
        home.join("Music"),
    ];
    for dir in &candidates {
        if let Some(found) = find_entry_case_insensitive(dir, cleaned_raw) {
            return Ok(found);
        }
        if let Some(alt) = stripped_filler {
            if let Some(found) = find_entry_case_insensitive(dir, alt) {
                return Ok(found);
            }
        }
    }

    Err(format!(
        "Could not find file or folder '{}' in Home, Desktop, Downloads, Documents, Pictures, Videos, or Music.",
        stripped_filler.unwrap_or(cleaned_raw)
    ))
}

/// Opens any existing file or folder with the OS default handler (cross-platform Windows & Linux).
pub fn open_user_path(raw_target: &str, location_hint: Option<&str>) -> Result<String, String> {
    let resolved = resolve_user_path(raw_target, location_hint)?;
    let kind = if resolved.is_dir() { "folder" } else { "file" };

    #[cfg(windows)]
    {
        let path_str = resolved.to_string_lossy().to_string();
        launch_windows_app(&path_str, &[])?;
        Ok(format!("Opened {kind} '{}'.", resolved.display()))
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(&resolved)
            .spawn()
            .map_err(|e| format!("Failed to open {kind} '{}': {e}", resolved.display()))?;
        Ok(format!("Opened {kind} '{}'.", resolved.display()))
    }
}

/// Validates and computes exact `(old_path, new_path)` for rename BEFORE prompting user confirmation.
pub fn preview_rename_user_path(
    old_target: &str,
    new_name: &str,
    location_hint: Option<&str>,
) -> Result<(PathBuf, PathBuf), String> {
    let guard = SafetyGuard::new();
    guard.validate_safe_user_path(old_target)?;
    guard.validate_safe_user_path(new_name)?;
    let old_path = resolve_user_path(old_target, location_hint)?;
    guard.validate_destructive_target(&old_path)?;

    let cleaned_new = new_name.trim().trim_matches('"').trim_matches('\'');
    if cleaned_new.is_empty()
        || cleaned_new.contains('/')
        || cleaned_new.contains('\\')
        || cleaned_new.contains("..")
    {
        return Err("Provide a valid new file/folder name without path separators.".into());
    }

    let mut final_new_name = cleaned_new.to_string();
    if old_path.is_file() && !cleaned_new.contains('.') {
        if let Some(ext) = old_path.extension().and_then(|e| e.to_str()) {
            final_new_name = format!("{cleaned_new}.{ext}");
        }
    }

    let parent = old_path
        .parent()
        .ok_or_else(|| "Cannot determine parent directory for rename.".to_string())?;
    let new_path = parent.join(&final_new_name);
    guard.validate_resolved_path(&new_path)?;
    if new_path.exists() {
        return Err(format!(
            "Cannot rename because '{}' already exists.",
            new_path.display()
        ));
    }
    Ok((old_path, new_path))
}

/// Safely renames a file or folder within its parent directory (never overwrites existing files).
pub fn rename_user_path(
    old_target: &str,
    new_name: &str,
    location_hint: Option<&str>,
) -> Result<String, String> {
    let (old_path, new_path) = preview_rename_user_path(old_target, new_name, location_hint)?;

    std::fs::rename(&old_path, &new_path)
        .map_err(|e| format!("Failed to rename '{}': {e}", old_path.display()))?;

    let old_label = old_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(old_target);
    let final_new_name = new_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(new_name);
    let parent_display = old_path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    Ok(format!(
        "Renamed '{}' to '{}' in '{}'.",
        old_label, final_new_name, parent_display
    ))
}

/// Validates and resolves the exact target path BEFORE prompting user confirmation for deletion.
pub fn preview_delete_user_path(
    raw_target: &str,
    location_hint: Option<&str>,
) -> Result<PathBuf, String> {
    let guard = SafetyGuard::new();
    guard.validate_safe_user_path(raw_target)?;
    let target_path = resolve_user_path(raw_target, location_hint)?;
    guard.validate_destructive_target(&target_path)?;
    Ok(target_path)
}

/// Safely moves a validated user file or folder to the system Recycle Bin / Trash
/// (never deletes OS system files, protected secret files, or top-level user directories).
pub fn delete_user_path(raw_target: &str, location_hint: Option<&str>) -> Result<String, String> {
    let target_path = preview_delete_user_path(raw_target, location_hint)?;
    let kind = if target_path.is_dir() { "folder" } else { "file" };

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{
            SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
            FO_DELETE, SHFILEOPSTRUCTW,
        };

        let mut wide: Vec<u16> = target_path.as_os_str().encode_wide().collect();
        wide.push(0);
        wide.push(0); // double-null terminated

        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0)
                as u16,
            ..Default::default()
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 || op.fAnyOperationsAborted.as_bool() {
            return Err(format!(
                "Failed to move {kind} '{}' to Recycle Bin (code {code}).",
                target_path.display()
            ));
        }
        return Ok(format!(
            "Moved {kind} '{}' to the Windows Recycle Bin.",
            target_path.display()
        ));
    }

    #[cfg(not(windows))]
    {
        if Command::new("gio")
            .arg("trash")
            .arg(&target_path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Moved {kind} '{}' to Trash.", target_path.display()));
        }
        if Command::new("kioclient5")
            .arg("move")
            .arg(&target_path)
            .arg("trash:/")
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Moved {kind} '{}' to Trash.", target_path.display()));
        }

        // Freedesktop Trash fallback (~/.local/share/Trash/files)
        let home = user_home_dir()?;
        let trash_files = home.join(".local/share/Trash/files");
        let trash_info = home.join(".local/share/Trash/info");
        std::fs::create_dir_all(&trash_files)
            .map_err(|e| format!("Failed to prepare Trash directory: {e}"))?;
        std::fs::create_dir_all(&trash_info)
            .map_err(|e| format!("Failed to prepare Trash info directory: {e}"))?;

        let base_name = target_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item");
        let mut dest_name = base_name.to_string();
        let mut dest = trash_files.join(&dest_name);
        if dest.exists() {
            let ts = chrono::Utc::now().timestamp();
            dest_name = format!("{base_name}.{ts}");
            dest = trash_files.join(&dest_name);
        }
        let info_content = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            target_path.display(),
            chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S")
        );
        let _ = std::fs::write(trash_info.join(format!("{dest_name}.trashinfo")), info_content);
        std::fs::rename(&target_path, &dest)
            .map_err(|e| format!("Failed to move {kind} '{}' to Trash: {e}", target_path.display()))?;
        Ok(format!("Moved {kind} '{}' to Trash.", target_path.display()))
    }
}

/// Creates a new folder in the requested standard or absolute location.
pub fn create_user_folder(folder_name: &str, location_hint: Option<&str>) -> Result<String, String> {
    let guard = SafetyGuard::new();
    guard.validate_safe_user_path(folder_name)?;
    if let Some(loc) = location_hint {
        guard.validate_safe_user_path(loc)?;
    }
    let cleaned = folder_name.trim().trim_matches('"').trim_matches('\'');
    if cleaned.is_empty() || cleaned.contains("..") {
        return Err("Invalid folder name.".into());
    }
    let target = if let Some(loc) = location_hint {
        if cleaned.contains('/') || cleaned.contains('\\') {
            return Err("Provide a folder name without separators when specifying a parent folder.".into());
        }
        resolve_location_dir(loc)?.join(cleaned)
    } else if cleaned.starts_with('~') || PathBuf::from(cleaned).is_absolute() {
        expand_home_prefix(cleaned)
    } else {
        user_home_dir()?.join("Desktop").join(cleaned)
    };

    guard.validate_resolved_path(&target)?;
    if target.exists() {
        return Err(format!("Folder '{}' already exists.", target.display()));
    }
    std::fs::create_dir_all(&target)
        .map_err(|e| format!("Failed to create folder '{}': {e}", target.display()))?;
    Ok(format!("Created folder '{}'.", target.display()))
}

pub fn adjust_volume(action: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            VIRTUAL_KEY, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
        };
        let vk: VIRTUAL_KEY = match action {
            "mute" => VK_VOLUME_MUTE,
            "up" => VK_VOLUME_UP,
            "down" => VK_VOLUME_DOWN,
            _ => return Err("Unknown volume action".into()),
        };
        let repeats = if action == "mute" { 1 } else { 3 };
        unsafe {
            for _ in 0..repeats {
                let seq = [
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: vk,
                                wScan: 0,
                                dwFlags: Default::default(),
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: vk,
                                wScan: 0,
                                dwFlags: KEYEVENTF_KEYUP,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    },
                ];
                SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
            }
        }
        Ok(format!("Adjusted system volume ({action})."))
    }
    #[cfg(not(windows))]
    {
        let wpctl_args: &[&str] = match action {
            "mute" => &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
            "up" => &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%+"],
            "down" => &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"],
            _ => return Err("Unknown volume action".into()),
        };
        if Command::new("wpctl")
            .args(wpctl_args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Adjusted system volume ({action}) via PipeWire."));
        }
        let amixer_args: &[&str] = match action {
            "mute" => &["sset", "Master", "toggle"],
            "up" => &["sset", "Master", "5%+"],
            "down" => &["sset", "Master", "5%-"],
            _ => return Err("Unknown volume action".into()),
        };
        if Command::new("amixer")
            .args(amixer_args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(format!("Adjusted system volume ({action}) via ALSA."));
        }
        Err("Failed to adjust volume (neither wpctl nor amixer succeeded).".into())
    }
}

pub fn lock_workstation() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Shutdown::LockWorkStation;
        unsafe {
            LockWorkStation().map_err(|e| format!("LockWorkStation failed: {e}"))?;
        }
        Ok("Windows workstation locked.".into())
    }
    #[cfg(not(windows))]
    {
        if Command::new("loginctl")
            .arg("lock-session")
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok("Linux session locked via loginctl.".into());
        }
        if Command::new("xdg-screensaver")
            .arg("lock")
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok("Screen locked via xdg-screensaver.".into());
        }
        Err("Could not lock session (loginctl / xdg-screensaver unavailable).".into())
    }
}

pub fn search_user_files(query: &str, max_results: usize) -> Vec<String> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let base = PathBuf::from(home);
        for sub in ["Documents", "Desktop", "Downloads"] {
            let p = base.join(sub);
            if p.exists() {
                roots.push(p);
            }
        }
    }

    let mut matches = Vec::new();
    for root in roots {
        if matches.len() >= max_results {
            break;
        }
        walk_limited(&root, &needle, 0, 3, &mut matches, max_results);
    }
    matches
}

fn walk_limited(
    dir: &PathBuf,
    needle: &str,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<String>,
    limit: usize,
) {
    if depth > max_depth || out.len() >= limit {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if out.len() >= limit {
            break;
        }
        let path = entry.path();
        if SafetyGuard::new().validate_resolved_path(&path).is_err() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if name.contains(needle) {
            out.push(path.display().to_string());
        }
        if path.is_dir() {
            walk_limited(&path, needle, depth + 1, max_depth, out, limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_text_editor_and_file_explorer_aliases() {
        assert_eq!(resolve_known_app("text editor"), Some(("notepad", "notepad.exe")));
        assert_eq!(resolve_known_app("notepad"), Some(("notepad", "notepad.exe")));
        assert_eq!(resolve_known_app("file explorer"), Some(("explorer", "explorer.exe")));
        assert_eq!(resolve_known_app("chrome"), Some(("chrome", "chrome.exe")));
    }

    #[test]
    fn resolves_and_renames_user_paths_safely() {
        let temp_base = std::env::temp_dir().join(format!("skydesk_path_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_base);
        std::fs::create_dir_all(&temp_base).unwrap();
        let file_path = temp_base.join("Messi.jpg");
        std::fs::write(&file_path, b"test").unwrap();

        let loc = temp_base.to_string_lossy().to_string();
        let resolved = resolve_user_path("messi.jpg file", Some(&loc)).unwrap();
        assert_eq!(resolved, file_path);

        let renamed_msg = rename_user_path("messi.jpg", "leo", Some(&loc)).unwrap();
        assert!(renamed_msg.contains("leo.jpg"));
        assert!(temp_base.join("leo.jpg").exists());
        assert!(!file_path.exists());

        assert!(resolve_user_path("../secret", None).is_err());
        assert!(resolve_user_path("/etc/passwd", None).is_err());
        assert!(preview_delete_user_path("/etc/hosts", None).is_err());

        let guard = SafetyGuard::new();
        let ctrl = ControlSettings::default();
        assert!(open_application("cmd", &ctrl, &guard).is_err());
        assert!(open_application("powershell", &ctrl, &guard).is_err());

        let _ = std::fs::remove_dir_all(&temp_base);
    }
}
