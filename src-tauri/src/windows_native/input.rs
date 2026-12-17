#[derive(Debug, Clone)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[cfg(windows)]
mod win_impl {
    use super::MouseButton;
    use std::thread;
    use std::time::Duration;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
        MOUSEINPUT, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
        VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7,
        VK_F8, VK_F9, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
        VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    };
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    fn normalize_coords(x: i32, y: i32) -> (i32, i32) {
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
            let nx = (((x - vx) as i64 * 65535) / vw as i64).clamp(0, 65535) as i32;
            let ny = (((y - vy) as i64 * 65535) / vh as i64).clamp(0, 65535) as i32;
            (nx, ny)
        }
    }

    fn send_mouse(flags: u32, dx: i32, dy: i32, mouse_data: u32) -> Result<(), String> {
        unsafe {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: mouse_data,
                        dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS(flags),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let sent = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
            if sent == 0 {
                Err("Win32 SendInput mouse call failed".into())
            } else {
                Ok(())
            }
        }
    }

    pub fn move_mouse(x: i32, y: i32) -> Result<(), String> {
        let (nx, ny) = normalize_coords(x, y);
        send_mouse(
            (MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK).0,
            nx,
            ny,
            0,
        )
    }

    pub fn click(x: i32, y: i32, button: MouseButton, double: bool) -> Result<(), String> {
        move_mouse(x, y)?;
        thread::sleep(Duration::from_millis(45));
        let (down, up) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN.0, MOUSEEVENTF_LEFTUP.0),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN.0, MOUSEEVENTF_RIGHTUP.0),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN.0, MOUSEEVENTF_MIDDLEUP.0),
        };
        let clicks = if double { 2 } else { 1 };
        for i in 0..clicks {
            send_mouse(down, 0, 0, 0)?;
            thread::sleep(Duration::from_millis(45));
            send_mouse(up, 0, 0, 0)?;
            if i + 1 < clicks {
                thread::sleep(Duration::from_millis(75));
            }
        }
        thread::sleep(Duration::from_millis(35));
        Ok(())
    }

    pub fn drag_and_drop(from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
        move_mouse(from_x, from_y)?;
        thread::sleep(Duration::from_millis(30));
        send_mouse(MOUSEEVENTF_LEFTDOWN.0, 0, 0, 0)?;
        thread::sleep(Duration::from_millis(60));
        let steps = 10;
        for step in 1..=steps {
            let ix = from_x + ((to_x - from_x) * step) / steps;
            let iy = from_y + ((to_y - from_y) * step) / steps;
            move_mouse(ix, iy)?;
            thread::sleep(Duration::from_millis(12));
        }
        send_mouse(MOUSEEVENTF_LEFTUP.0, 0, 0, 0)?;
        Ok(())
    }

    pub fn scroll(delta_y: i32) -> Result<(), String> {
        // Windows WHEEL_DELTA is 120 per notch
        let amount = (delta_y * 120) as u32;
        send_mouse(MOUSEEVENTF_WHEEL.0, 0, 0, amount)
    }

    pub fn type_text(text: &str) -> Result<(), String> {
        let mut inputs = Vec::with_capacity(text.encode_utf16().count() * 2);
        for code_unit in text.encode_utf16() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: code_unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: code_unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        if inputs.is_empty() {
            return Ok(());
        }
        unsafe {
            let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            if sent == 0 {
                Err("Win32 SendInput keyboard typing failed".into())
            } else {
                Ok(())
            }
        }
    }

    fn map_key(token: &str) -> Option<VIRTUAL_KEY> {
        let upper = token.trim().to_uppercase();
        Some(match upper.as_str() {
            "CTRL" | "CONTROL" => VK_CONTROL,
            "ALT" => VK_MENU,
            "SHIFT" => VK_SHIFT,
            "WIN" | "SUPER" | "META" => VK_LWIN,
            "ENTER" | "RETURN" => VK_RETURN,
            "TAB" => VK_TAB,
            "ESC" | "ESCAPE" => VK_ESCAPE,
            "SPACE" => VK_SPACE,
            "BACKSPACE" | "BACK" => VK_BACK,
            "DELETE" | "DEL" => VK_DELETE,
            "UP" => VK_UP,
            "DOWN" => VK_DOWN,
            "LEFT" => VK_LEFT,
            "RIGHT" => VK_RIGHT,
            "HOME" => VK_HOME,
            "END" => VK_END,
            "PGUP" | "PAGEUP" => VK_PRIOR,
            "PGDN" | "PAGEDOWN" => VK_NEXT,
            "F1" => VK_F1,
            "F2" => VK_F2,
            "F3" => VK_F3,
            "F4" => VK_F4,
            "F5" => VK_F5,
            "F6" => VK_F6,
            "F7" => VK_F7,
            "F8" => VK_F8,
            "F9" => VK_F9,
            "F10" => VK_F10,
            "F11" => VK_F11,
            "F12" => VK_F12,
            _ if upper.len() == 1 => {
                let b = upper.as_bytes()[0];
                if b.is_ascii_alphanumeric() {
                    VIRTUAL_KEY(b as u16)
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    pub fn send_shortcut(combo: &str) -> Result<(), String> {
        let parts: Vec<&str> = combo.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Err("Empty shortcut".into());
        }
        let mut keys = Vec::new();
        for p in parts {
            let vk = map_key(p).ok_or_else(|| format!("Unsupported key in shortcut: {p}"))?;
            keys.push(vk);
        }

        let mut inputs = Vec::new();
        for vk in &keys {
            let ext = if *vk == VK_LWIN || *vk == VK_MENU {
                KEYEVENTF_EXTENDEDKEY
            } else {
                Default::default()
            };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: *vk,
                        wScan: 0,
                        dwFlags: ext,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        for vk in keys.iter().rev() {
            let ext = if *vk == VK_LWIN || *vk == VK_MENU {
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            } else {
                KEYEVENTF_KEYUP
            };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: *vk,
                        wScan: 0,
                        dwFlags: ext,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }

        unsafe {
            let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            if sent == 0 {
                Err("Win32 SendInput shortcut failed".into())
            } else {
                Ok(())
            }
        }
    }

    pub fn get_cursor_position() -> Option<(i32, i32)> {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                Some((pt.x, pt.y))
            } else {
                None
            }
        }
    }

    pub fn release_all_modifiers() {
        let inputs: Vec<INPUT> = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN]
            .into_iter()
            .map(|vk| {
                let ext = if vk == VK_LWIN || vk == VK_MENU {
                    KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
                } else {
                    KEYEVENTF_KEYUP
                };
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: ext,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                }
            })
            .collect();
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
mod win_impl {
    use super::MouseButton;
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_uint, c_ulong};
    use std::process::Command;
    use std::thread;
    use std::time::Duration;

    #[repr(C)]
    struct Display {
        _private: [u8; 0],
    }

    extern "C" {
        fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XFlush(display: *mut Display) -> c_int;
        fn XDefaultScreen(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> c_ulong;
        fn XQueryPointer(
            display: *mut Display,
            w: c_ulong,
            root_return: *mut c_ulong,
            child_return: *mut c_ulong,
            root_x_return: *mut c_int,
            root_y_return: *mut c_int,
            win_x_return: *mut c_int,
            win_y_return: *mut c_int,
            mask_return: *mut c_uint,
        ) -> c_int;
        fn XStringToKeysym(string: *const c_char) -> c_ulong;
        fn XKeysymToKeycode(display: *mut Display, keysym: c_ulong) -> u8;
        fn XTestFakeMotionEvent(
            display: *mut Display,
            screen_number: c_int,
            x: c_int,
            y: c_int,
            delay: c_ulong,
        ) -> c_int;
        fn XTestFakeButtonEvent(
            display: *mut Display,
            button: c_uint,
            is_press: c_int,
            delay: c_ulong,
        ) -> c_int;
        fn XTestFakeKeyEvent(
            display: *mut Display,
            keycode: c_uint,
            is_press: c_int,
            delay: c_ulong,
        ) -> c_int;
    }

    struct XDisplay(*mut Display);
    impl XDisplay {
        fn open() -> Result<Self, String> {
            unsafe {
                let d = XOpenDisplay(std::ptr::null());
                if d.is_null() {
                    Err("Cannot open X11 display (check DISPLAY or use XWayland/xdotool/ydotool).".into())
                } else {
                    Ok(Self(d))
                }
            }
        }
    }
    impl Drop for XDisplay {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    XCloseDisplay(self.0);
                }
            }
        }
    }

    fn map_x11_keysym(token: &str) -> Option<(&'static str, bool)> {
        let upper = token.trim().to_uppercase();
        match upper.as_str() {
            "CTRL" | "CONTROL" => Some(("Control_L", false)),
            "ALT" => Some(("Alt_L", false)),
            "SHIFT" => Some(("Shift_L", false)),
            "WIN" | "SUPER" | "META" => Some(("Super_L", false)),
            "ENTER" | "RETURN" => Some(("Return", false)),
            "TAB" => Some(("Tab", false)),
            "ESC" | "ESCAPE" => Some(("Escape", false)),
            "SPACE" => Some(("space", false)),
            "BACKSPACE" | "BACK" => Some(("BackSpace", false)),
            "DELETE" | "DEL" => Some(("Delete", false)),
            "UP" => Some(("Up", false)),
            "DOWN" => Some(("Down", false)),
            "LEFT" => Some(("Left", false)),
            "RIGHT" => Some(("Right", false)),
            "HOME" => Some(("Home", false)),
            "END" => Some(("End", false)),
            "PGUP" | "PAGEUP" => Some(("Page_Up", false)),
            "PGDN" | "PAGEDOWN" => Some(("Page_Down", false)),
            "F1" => Some(("F1", false)),
            "F2" => Some(("F2", false)),
            "F3" => Some(("F3", false)),
            "F4" => Some(("F4", false)),
            "F5" => Some(("F5", false)),
            "F6" => Some(("F6", false)),
            "F7" => Some(("F7", false)),
            "F8" => Some(("F8", false)),
            "F9" => Some(("F9", false)),
            "F10" => Some(("F10", false)),
            "F11" => Some(("F11", false)),
            "F12" => Some(("F12", false)),
            _ => None,
        }
    }

    fn keycode_for_name(d: *mut Display, name: &str) -> Option<c_uint> {
        let c_name = CString::new(name).ok()?;
        unsafe {
            let sym = XStringToKeysym(c_name.as_ptr());
            if sym == 0 {
                return None;
            }
            let code = XKeysymToKeycode(d, sym);
            if code == 0 { None } else { Some(code as c_uint) }
        }
    }

    pub fn move_mouse(x: i32, y: i32) -> Result<(), String> {
        let disp = XDisplay::open()?;
        unsafe {
            let screen = XDefaultScreen(disp.0);
            XTestFakeMotionEvent(disp.0, screen, x, y, 0);
            XFlush(disp.0);
        }
        Ok(())
    }

    pub fn click(x: i32, y: i32, button: MouseButton, double: bool) -> Result<(), String> {
        let disp = XDisplay::open()?;
        let btn: c_uint = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
        };
        unsafe {
            let screen = XDefaultScreen(disp.0);
            XTestFakeMotionEvent(disp.0, screen, x, y, 0);
            XFlush(disp.0);
            thread::sleep(Duration::from_millis(45));
            let clicks = if double { 2 } else { 1 };
            for i in 0..clicks {
                XTestFakeButtonEvent(disp.0, btn, 1, 0);
                XFlush(disp.0);
                thread::sleep(Duration::from_millis(45));
                XTestFakeButtonEvent(disp.0, btn, 0, 0);
                XFlush(disp.0);
                if i + 1 < clicks {
                    thread::sleep(Duration::from_millis(75));
                }
            }
        }
        thread::sleep(Duration::from_millis(35));
        Ok(())
    }

    pub fn drag_and_drop(from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
        let disp = XDisplay::open()?;
        unsafe {
            let screen = XDefaultScreen(disp.0);
            XTestFakeMotionEvent(disp.0, screen, from_x, from_y, 0);
            XFlush(disp.0);
            thread::sleep(Duration::from_millis(25));
            XTestFakeButtonEvent(disp.0, 1, 1, 0);
            XFlush(disp.0);
            let steps = 10;
            for step in 1..=steps {
                let ix = from_x + ((to_x - from_x) * step) / steps;
                let iy = from_y + ((to_y - from_y) * step) / steps;
                XTestFakeMotionEvent(disp.0, screen, ix, iy, 0);
                XFlush(disp.0);
                thread::sleep(Duration::from_millis(12));
            }
            XTestFakeButtonEvent(disp.0, 1, 0, 0);
            XFlush(disp.0);
        }
        Ok(())
    }

    pub fn scroll(delta_y: i32) -> Result<(), String> {
        let disp = XDisplay::open()?;
        let btn: c_uint = if delta_y >= 0 { 4 } else { 5 };
        let count = delta_y.abs().clamp(1, 20);
        unsafe {
            for _ in 0..count {
                XTestFakeButtonEvent(disp.0, btn, 1, 0);
                XTestFakeButtonEvent(disp.0, btn, 0, 0);
            }
            XFlush(disp.0);
        }
        Ok(())
    }

    pub fn type_text(text: &str) -> Result<(), String> {
        if Command::new("xdotool")
            .args(["type", "--clearmodifiers", "--delay", "8", text])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(());
        }

        let disp = XDisplay::open()?;
        let shift_code = keycode_for_name(disp.0, "Shift_L");
        unsafe {
            for ch in text.chars() {
                let (sym_name, need_shift): (String, bool) = match ch {
                    '\n' | '\r' => ("Return".into(), false),
                    '\t' => ("Tab".into(), false),
                    ' ' => ("space".into(), false),
                    '.' => ("period".into(), false),
                    ',' => ("comma".into(), false),
                    '-' => ("minus".into(), false),
                    '_' => ("underscore".into(), true),
                    '=' => ("equal".into(), false),
                    '+' => ("plus".into(), true),
                    '/' => ("slash".into(), false),
                    '\\' => ("backslash".into(), false),
                    '|' => ("bar".into(), true),
                    ';' => ("semicolon".into(), false),
                    ':' => ("colon".into(), true),
                    '\'' => ("apostrophe".into(), false),
                    '"' => ("quotedbl".into(), true),
                    '(' => ("parenleft".into(), true),
                    ')' => ("parenright".into(), true),
                    '[' => ("bracketleft".into(), false),
                    ']' => ("bracketright".into(), false),
                    '{' => ("braceleft".into(), true),
                    '}' => ("braceright".into(), true),
                    '<' => ("less".into(), true),
                    '>' => ("greater".into(), true),
                    '!' => ("exclam".into(), true),
                    '@' => ("at".into(), true),
                    '#' => ("numbersign".into(), true),
                    '$' => ("dollar".into(), true),
                    '%' => ("percent".into(), true),
                    '^' => ("asciicircum".into(), true),
                    '&' => ("ampersand".into(), true),
                    '*' => ("asterisk".into(), true),
                    '?' => ("question".into(), true),
                    '~' => ("asciitilde".into(), true),
                    '`' => ("grave".into(), false),
                    c if c.is_ascii_uppercase() => (c.to_string(), true),
                    c if c.is_ascii_alphanumeric() => (c.to_string(), false),
                    _ => continue,
                };
                if let Some(code) = keycode_for_name(disp.0, &sym_name) {
                    if need_shift {
                        if let Some(sc) = shift_code {
                            XTestFakeKeyEvent(disp.0, sc, 1, 0);
                        }
                    }
                    XTestFakeKeyEvent(disp.0, code, 1, 0);
                    XTestFakeKeyEvent(disp.0, code, 0, 0);
                    if need_shift {
                        if let Some(sc) = shift_code {
                            XTestFakeKeyEvent(disp.0, sc, 0, 0);
                        }
                    }
                    XFlush(disp.0);
                    thread::sleep(Duration::from_millis(2));
                }
            }
            XFlush(disp.0);
        }
        Ok(())
    }

    pub fn send_shortcut(combo: &str) -> Result<(), String> {
        let parts: Vec<&str> = combo.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return Err("Empty shortcut".into());
        }
        let disp = XDisplay::open()?;
        let mut codes = Vec::new();
        for p in parts {
            let name = if let Some((sym, _)) = map_x11_keysym(p) {
                sym.to_string()
            } else if p.len() == 1 {
                p.to_lowercase()
            } else {
                return Err(format!("Unsupported X11 key in shortcut: {p}"));
            };
            let code = keycode_for_name(disp.0, &name)
                .ok_or_else(|| format!("Failed to resolve X11 keycode for '{p}'"))?;
            codes.push(code);
        }
        unsafe {
            for &code in &codes {
                XTestFakeKeyEvent(disp.0, code, 1, 0);
            }
            for &code in codes.iter().rev() {
                XTestFakeKeyEvent(disp.0, code, 0, 0);
            }
            XFlush(disp.0);
        }
        Ok(())
    }

    pub fn get_cursor_position() -> Option<(i32, i32)> {
        let disp = XDisplay::open().ok()?;
        unsafe {
            let root = XDefaultRootWindow(disp.0);
            let mut root_ret: c_ulong = 0;
            let mut child_ret: c_ulong = 0;
            let mut rx: c_int = 0;
            let mut ry: c_int = 0;
            let mut wx: c_int = 0;
            let mut wy: c_int = 0;
            let mut mask: c_uint = 0;
            let ok = XQueryPointer(
                disp.0,
                root,
                &mut root_ret,
                &mut child_ret,
                &mut rx,
                &mut ry,
                &mut wx,
                &mut wy,
                &mut mask,
            );
            if ok != 0 {
                Some((rx, ry))
            } else {
                None
            }
        }
    }

    pub fn release_all_modifiers() {
        let Ok(disp) = XDisplay::open() else {
            return;
        };
        let keys = [
            "Control_L",
            "Control_R",
            "Shift_L",
            "Shift_R",
            "Alt_L",
            "Alt_R",
            "Super_L",
        ];
        unsafe {
            for k in keys {
                if let Some(code) = keycode_for_name(disp.0, k) {
                    XTestFakeKeyEvent(disp.0, code, 0, 0);
                }
            }
            XFlush(disp.0);
        }
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
mod win_impl {
    use super::MouseButton;

    pub fn move_mouse(_x: i32, _y: i32) -> Result<(), String> {
        Ok(())
    }

    pub fn click(_x: i32, _y: i32, _button: MouseButton, _double: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn drag_and_drop(_from_x: i32, _from_y: i32, _to_x: i32, _to_y: i32) -> Result<(), String> {
        Ok(())
    }

    pub fn scroll(_delta_y: i32) -> Result<(), String> {
        Ok(())
    }

    pub fn type_text(_text: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn send_shortcut(_combo: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn get_cursor_position() -> Option<(i32, i32)> {
        None
    }

    pub fn release_all_modifiers() {}
}

pub fn move_mouse(x: i32, y: i32) -> Result<(), String> {
    win_impl::move_mouse(x, y)
}

pub fn click(x: i32, y: i32, button: MouseButton, double: bool) -> Result<(), String> {
    win_impl::click(x, y, button, double)
}

pub fn drag_and_drop(from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
    win_impl::drag_and_drop(from_x, from_y, to_x, to_y)
}

pub fn scroll(delta_y: i32) -> Result<(), String> {
    win_impl::scroll(delta_y)
}

pub fn type_text(text: &str) -> Result<(), String> {
    win_impl::type_text(text)
}

pub fn send_shortcut(combo: &str) -> Result<(), String> {
    win_impl::send_shortcut(combo)
}

pub fn get_cursor_position() -> Option<(i32, i32)> {
    win_impl::get_cursor_position()
}

pub fn release_all_modifiers() {
    win_impl::release_all_modifiers();
}

pub fn ease_out_cubic(t: f64) -> f64 {
    let clamped = t.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

pub fn interpolate_point(start: (i32, i32), end: (i32, i32), progress: f64) -> (i32, i32) {
    let e = ease_out_cubic(progress);
    let x = (start.0 as f64 + (end.0 - start.0) as f64 * e).round() as i32;
    let y = (start.1 as f64 + (end.1 - start.1) as f64 * e).round() as i32;
    (x, y)
}

/// Smoothly glides the OS mouse cursor to `(target_x, target_y)` on both Windows (`SendInput`)
/// and Linux (`XTest`), always reaching the exact target pixel cleanly while honoring `SafetyGuard`.
pub fn smooth_move_mouse(
    target_x: i32,
    target_y: i32,
    guard: &crate::security::permissions::SafetyGuard,
) -> Result<(), String> {
    guard.check_not_stopped()?;
    let Some(start) = get_cursor_position() else {
        return move_mouse(target_x, target_y);
    };

    let dist = (((target_x - start.0).pow(2) + (target_y - start.1).pow(2)) as f64).sqrt();
    if dist < 4.0 {
        return move_mouse(target_x, target_y);
    }

    let steps: usize = 12;
    let step_delay = std::time::Duration::from_millis(9);

    for i in 1..=steps {
        guard.check_not_stopped()?;
        let next = interpolate_point(start, (target_x, target_y), i as f64 / steps as f64);
        move_mouse(next.0, next.1)?;
        std::thread::sleep(step_delay);
    }
    move_mouse(target_x, target_y)?;
    Ok(())
}

pub fn smooth_click(
    x: i32,
    y: i32,
    button: MouseButton,
    double: bool,
    guard: &crate::security::permissions::SafetyGuard,
) -> Result<(), String> {
    smooth_move_mouse(x, y, guard)?;
    std::thread::sleep(std::time::Duration::from_millis(40));
    click(x, y, button, double)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_and_interpolates_cursor_points() {
        assert_eq!(interpolate_point((100, 200), (500, 600), 0.0), (100, 200));
        assert_eq!(interpolate_point((100, 200), (500, 600), 1.0), (500, 600));
        let mid = interpolate_point((0, 0), (1000, 1000), 0.5);
        assert!(mid.0 > 500 && mid.0 < 1000);
    }
}

