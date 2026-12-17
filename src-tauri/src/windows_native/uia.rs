use crate::models::{UiElementInfo, WindowInfo};

#[cfg(windows)]
mod win_impl {
    use crate::models::{UiElementInfo, WindowInfo};
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::{Interface, BOOL};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
        IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationValuePattern,
        TreeScope_Subtree, UIA_ButtonControlTypeId, UIA_EditControlTypeId,
        UIA_HyperlinkControlTypeId, UIA_InvokePatternId, UIA_ListItemControlTypeId,
        UIA_MenuItemControlTypeId, UIA_SelectionItemPatternId, UIA_TabItemControlTypeId,
        UIA_ValuePatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowTextLengthW,
        GetWindowTextW, IsWindowVisible,
    };

    struct EnumState {
        foreground: HWND,
        windows: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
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
        if title.is_empty() || title == "Program Manager" {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let state = &mut *(lparam.0 as *mut EnumState);
        state.windows.push(WindowInfo {
            title,
            process_name: String::new(),
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            is_foreground: hwnd == state.foreground,
        });
        BOOL(1)
    }

    pub fn list_visible_windows() -> Vec<WindowInfo> {
        unsafe {
            let fg = GetForegroundWindow();
            let mut state = EnumState {
                foreground: fg,
                windows: Vec::new(),
            };
            let _ = EnumWindows(Some(enum_window_cb), LPARAM(&mut state as *mut _ as isize));
            state.windows
        }
    }

    fn control_type_label(id: i32) -> &'static str {
        match id {
            x if x == UIA_ButtonControlTypeId.0 => "Button",
            x if x == UIA_EditControlTypeId.0 => "Edit",
            x if x == UIA_ListItemControlTypeId.0 => "ListItem",
            x if x == UIA_MenuItemControlTypeId.0 => "MenuItem",
            x if x == UIA_HyperlinkControlTypeId.0 => "Link",
            x if x == UIA_TabItemControlTypeId.0 => "TabItem",
            _ => "Control",
        }
    }

    fn collect_elements_from_hwnd(hwnd: HWND, max_items: usize) -> Vec<UiElementInfo> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let result = (|| -> Option<Vec<UiElementInfo>> {
                if hwnd.0.is_null() {
                    return Some(Vec::new());
                }
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
                let root: IUIAutomationElement = uia.ElementFromHandle(hwnd).ok()?;
                let true_cond: IUIAutomationCondition = uia.CreateTrueCondition().ok()?;
                let array = root.FindAll(TreeScope_Subtree, &true_cond).ok()?;
                let count = array.Length().ok()?;
                let mut out = Vec::new();
                for i in 0..count {
                    if out.len() >= max_items {
                        break;
                    }
                    let Ok(el) = array.GetElement(i) else { continue };
                    let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                    let auto_id = el
                        .CurrentAutomationId()
                        .map(|b| b.to_string())
                        .unwrap_or_default();
                    if name.trim().is_empty() && auto_id.trim().is_empty() {
                        continue;
                    }
                    let ctrl = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                    let rect = el.CurrentBoundingRectangle().unwrap_or_default();
                    let w = rect.right - rect.left;
                    let h = rect.bottom - rect.top;
                    if w <= 0 || h <= 0 {
                        continue;
                    }
                    let enabled = el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true);
                    out.push(UiElementInfo {
                        name,
                        control_type: control_type_label(ctrl).to_string(),
                        automation_id: auto_id,
                        x: rect.left,
                        y: rect.top,
                        width: w,
                        height: h,
                        is_enabled: enabled,
                    });
                }
                Some(out)
            })();
            if need_uninit {
                CoUninitialize();
            }
            result.unwrap_or_default()
        }
    }

    pub fn inspect_foreground_ui_elements(max_items: usize) -> Vec<UiElementInfo> {
        unsafe {
            let fg = GetForegroundWindow();
            let mut title_buf = [0u16; 128];
            let len = GetWindowTextW(fg, &mut title_buf);
            let fg_title = if len > 0 {
                OsString::from_wide(&title_buf[..len as usize])
                    .to_string_lossy()
                    .to_lowercase()
            } else {
                String::new()
            };
            // If SKYDESK itself is focused, avoid returning SKYDESK's own buttons; prefer Shell Desktop
            if fg.0.is_null() || fg_title.starts_with("skydesk") {
                return inspect_desktop_elements(max_items);
            }
            collect_elements_from_hwnd(fg, max_items)
        }
    }

    pub fn inspect_desktop_elements(max_items: usize) -> Vec<UiElementInfo> {
        unsafe {
            let shell = GetShellWindow();
            collect_elements_from_hwnd(shell, max_items)
        }
    }

    /// Selects a UI item (e.g. a Desktop icon or Explorer folder row) using UIA SelectionItemPattern
    /// WITHOUT invoking/opening it. Returns false cleanly if SelectionItemPattern is unsupported.
    pub fn find_element_rect_by_name(target_name: &str) -> Option<(i32, i32, i32, i32)> {
        let needle = target_name.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let found = (|| -> Option<(i32, i32, i32, i32)> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
                for hwnd in [GetForegroundWindow(), GetShellWindow()] {
                    if hwnd.0.is_null() {
                        continue;
                    }
                    let Ok(root) = uia.ElementFromHandle(hwnd) else { continue };
                    let Ok(cond) = uia.CreateTrueCondition() else { continue };
                    let Ok(array) = root.FindAll(TreeScope_Subtree, &cond) else { continue };
                    let count = array.Length().unwrap_or(0);
                    for i in 0..count {
                        let Ok(el) = array.GetElement(i) else { continue };
                        let name = el
                            .CurrentName()
                            .map(|b| b.to_string().to_lowercase())
                            .unwrap_or_default();
                        if name == needle || name.contains(&needle) {
                            if let Ok(rect) = el.CurrentBoundingRectangle() {
                                let w = rect.right - rect.left;
                                let h = rect.bottom - rect.top;
                                if w > 0 && h > 0 {
                                    return Some((rect.left, rect.top, w, h));
                                }
                            }
                        }
                    }
                }
                None
            })();
            if need_uninit {
                CoUninitialize();
            }
            found
        }
    }

    pub fn select_element_by_name(target_name: &str) -> Result<bool, String> {
        let needle = target_name.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(false);
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let res = (|| -> Result<bool, String> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                for hwnd in [GetForegroundWindow(), GetShellWindow()] {
                    if hwnd.0.is_null() {
                        continue;
                    }
                    let Ok(root) = uia.ElementFromHandle(hwnd) else { continue };
                    let Ok(cond) = uia.CreateTrueCondition() else { continue };
                    let Ok(array) = root.FindAll(TreeScope_Subtree, &cond) else { continue };
                    let count = array.Length().unwrap_or(0);
                    for i in 0..count {
                        let Ok(el) = array.GetElement(i) else { continue };
                        let name = el
                            .CurrentName()
                            .map(|b| b.to_string().to_lowercase())
                            .unwrap_or_default();
                        if name == needle || name.contains(&needle) {
                            if let Ok(pattern_unk) = el.GetCurrentPattern(UIA_SelectionItemPatternId) {
                                if let Ok(sel) = pattern_unk.cast::<IUIAutomationSelectionItemPattern>() {
                                    sel.Select().map_err(|e| e.to_string())?;
                                    return Ok(true);
                                }
                            }
                        }
                    }
                }
                Ok(false)
            })();
            if need_uninit {
                CoUninitialize();
            }
            res
        }
    }

    pub fn invoke_element_by_name(target_name: &str) -> Result<bool, String> {
        let needle = target_name.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(false);
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let res = (|| -> Result<bool, String> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                let fg = GetForegroundWindow();
                if fg.0.is_null() {
                    return Ok(false);
                }
                let root = uia.ElementFromHandle(fg).map_err(|e| e.to_string())?;
                let cond = uia.CreateTrueCondition().map_err(|e| e.to_string())?;
                let array = root
                    .FindAll(TreeScope_Subtree, &cond)
                    .map_err(|e| e.to_string())?;
                let count = array.Length().map_err(|e| e.to_string())?;
                for i in 0..count {
                    let Ok(el) = array.GetElement(i) else { continue };
                    let name = el
                        .CurrentName()
                        .map(|b| b.to_string().to_lowercase())
                        .unwrap_or_default();
                    if name == needle || name.contains(&needle) {
                        // Never invoke ListItem/TreeItem/Folder via InvokePattern during generic background click (it opens folders instead of selecting them!)
                        let ctrl = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                        let is_safe_invoke = ctrl == UIA_ButtonControlTypeId.0
                            || ctrl == UIA_MenuItemControlTypeId.0
                            || ctrl == UIA_HyperlinkControlTypeId.0
                            || ctrl == UIA_TabItemControlTypeId.0;
                        if is_safe_invoke {
                            if let Ok(pattern_unk) = el.GetCurrentPattern(UIA_InvokePatternId) {
                                if let Ok(invoke) = pattern_unk.cast::<IUIAutomationInvokePattern>() {
                                    invoke.Invoke().map_err(|e| e.to_string())?;
                                    return Ok(true);
                                }
                            }
                        }
                        let _ = el.SetFocus();
                        return Ok(true);
                    }
                }
                Ok(false)
            })();
            if need_uninit {
                CoUninitialize();
            }
            res
        }
    }

    pub fn try_background_uia_action(target_name: &str, text: Option<&str>) -> Result<bool, String> {
        let needle = target_name.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(false);
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let res = (|| -> Result<bool, String> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                let fg = GetForegroundWindow();
                if fg.0.is_null() {
                    return Ok(false);
                }
                let root = uia.ElementFromHandle(fg).map_err(|e| e.to_string())?;
                let cond = uia.CreateTrueCondition().map_err(|e| e.to_string())?;
                let array = root
                    .FindAll(TreeScope_Subtree, &cond)
                    .map_err(|e| e.to_string())?;
                let count = array.Length().map_err(|e| e.to_string())?;
                for i in 0..count {
                    let Ok(el) = array.GetElement(i) else { continue };
                    let name = el
                        .CurrentName()
                        .map(|b| b.to_string().to_lowercase())
                        .unwrap_or_default();
                    let auto_id = el
                        .CurrentAutomationId()
                        .map(|b| b.to_string().to_lowercase())
                        .unwrap_or_default();
                    if name == needle || name.contains(&needle) || (!auto_id.is_empty() && auto_id == needle) {
                        if let Some(txt) = text {
                            if let Ok(pattern_unk) = el.GetCurrentPattern(UIA_ValuePatternId) {
                                if let Ok(vp) = pattern_unk.cast::<IUIAutomationValuePattern>() {
                                    vp.SetValue(&windows::core::BSTR::from(txt))
                                        .map_err(|e| e.to_string())?;
                                    return Ok(true);
                                }
                            }
                            return Ok(false);
                        }
                        // Never invoke ListItem/TreeItem/Folder via InvokePattern during generic background click (it opens folders instead of selecting them!)
                        let ctrl = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                        let is_safe_invoke = ctrl == UIA_ButtonControlTypeId.0
                            || ctrl == UIA_MenuItemControlTypeId.0
                            || ctrl == UIA_HyperlinkControlTypeId.0
                            || ctrl == UIA_TabItemControlTypeId.0;
                        if is_safe_invoke {
                            if let Ok(pattern_unk) = el.GetCurrentPattern(UIA_InvokePatternId) {
                                if let Ok(invoke) = pattern_unk.cast::<IUIAutomationInvokePattern>() {
                                    invoke.Invoke().map_err(|e| e.to_string())?;
                                    return Ok(true);
                                }
                            }
                        }
                    }
                }
                Ok(false)
            })();
            if need_uninit {
                CoUninitialize();
            }
            res
        }
    }
}

#[cfg(all(not(windows), target_os = "linux"))]
mod win_impl {
    use crate::models::{UiElementInfo, WindowInfo};
    use std::process::Command;

    pub fn list_visible_windows() -> Vec<WindowInfo> {
        if let Ok(xcap_wins) = xcap::Window::all() {
            let mut fast_list = Vec::new();
            for w in xcap_wins {
                if w.is_minimized().unwrap_or(false) {
                    continue;
                }
                let title = w.title().unwrap_or_default();
                if title.trim().is_empty() {
                    continue;
                }
                let process_name = w.app_name().unwrap_or_default();
                fast_list.push(WindowInfo {
                    title,
                    process_name,
                    x: w.x().unwrap_or(0),
                    y: w.y().unwrap_or(0),
                    width: w.width().unwrap_or(0) as i32,
                    height: w.height().unwrap_or(0) as i32,
                    is_foreground: w.is_focused().unwrap_or(false),
                });
                if fast_list.len() >= 28 {
                    break;
                }
            }
            if !fast_list.is_empty() {
                return fast_list;
            }
        }

        let active_id = Command::new("xprop")
            .args(["-root", "_NET_ACTIVE_WINDOW"])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                s.split('#').nth(1).map(|id| id.trim().to_lowercase())
            });

        let mut windows = Vec::new();
        let stack_out = Command::new("xprop")
            .args(["-root", "_NET_CLIENT_LIST_STACKING"])
            .output()
            .ok()
            .filter(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                s.contains('#')
            })
            .or_else(|| {
                Command::new("xprop")
                    .args(["-root", "_NET_CLIENT_LIST"])
                    .output()
                    .ok()
            });

        if let Some(out) = stack_out {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(list_part) = text.split('#').nth(1) {
                // Reverse so top-most windows in _NET_CLIENT_LIST_STACKING appear first
                let ids: Vec<&str> = list_part
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .rev()
                    .take(28)
                    .collect();
                for raw_id in ids {
                    let id_lower = raw_id.to_lowercase();
                    let name_out = Command::new("xprop")
                        .args(["-id", raw_id, "_NET_WM_NAME", "WM_NAME", "WM_CLASS"])
                        .output()
                        .ok();
                    let (title, wm_class) = name_out
                        .map(|o| {
                            let s = String::from_utf8_lossy(&o.stdout);
                            let mut t = String::new();
                            let mut cls = String::new();
                            for line in s.lines() {
                                if line.starts_with("WM_CLASS") {
                                    if let Some(idx) = line.find('=') {
                                        cls = line[idx + 1..]
                                            .trim()
                                            .trim_matches('"')
                                            .to_string();
                                    }
                                } else if t.is_empty() {
                                    if let Some(idx) = line.find('=') {
                                        let val = line[idx + 1..].trim().trim_matches('"');
                                        if !val.is_empty() && !val.contains("not found") {
                                            t = val.to_string();
                                        }
                                    }
                                }
                            }
                            (t, cls)
                        })
                        .unwrap_or_default();
                    if title.is_empty() {
                        continue;
                    }
                    windows.push(WindowInfo {
                        title,
                        process_name: wm_class,
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                        is_foreground: active_id.as_deref() == Some(id_lower.as_str()),
                    });
                }
            }
        }

        if windows.is_empty() {
            windows.push(WindowInfo {
                title: "SKYDESK Companion".into(),
                process_name: "skydesk".into(),
                x: 0,
                y: 0,
                width: 1280,
                height: 720,
                is_foreground: true,
            });
        }
        windows
    }

    pub fn inspect_foreground_ui_elements(_max_items: usize) -> Vec<UiElementInfo> {
        Vec::new()
    }

    pub fn inspect_desktop_elements(_max_items: usize) -> Vec<UiElementInfo> {
        Vec::new()
    }

    pub fn select_element_by_name(_target_name: &str) -> Result<bool, String> {
        Ok(false)
    }

    pub fn find_element_rect_by_name(_target_name: &str) -> Option<(i32, i32, i32, i32)> {
        None
    }

    pub fn invoke_element_by_name(_target_name: &str) -> Result<bool, String> {
        Ok(false)
    }

    pub fn try_background_uia_action(_target_name: &str, _text: Option<&str>) -> Result<bool, String> {
        Ok(false)
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
mod win_impl {
    use crate::models::{UiElementInfo, WindowInfo};

    pub fn list_visible_windows() -> Vec<WindowInfo> {
        vec![WindowInfo {
            title: "SKYDESK Companion".into(),
            process_name: "skydesk".into(),
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
            is_foreground: true,
        }]
    }

    pub fn inspect_foreground_ui_elements(_max_items: usize) -> Vec<UiElementInfo> {
        Vec::new()
    }

    pub fn inspect_desktop_elements(_max_items: usize) -> Vec<UiElementInfo> {
        Vec::new()
    }

    pub fn select_element_by_name(_target_name: &str) -> Result<bool, String> {
        Ok(false)
    }

    pub fn find_element_rect_by_name(_target_name: &str) -> Option<(i32, i32, i32, i32)> {
        None
    }

    pub fn invoke_element_by_name(_target_name: &str) -> Result<bool, String> {
        Ok(false)
    }

    pub fn try_background_uia_action(_target_name: &str, _text: Option<&str>) -> Result<bool, String> {
        Ok(false)
    }
}

pub fn list_visible_windows() -> Vec<WindowInfo> {
    win_impl::list_visible_windows()
}

pub fn inspect_foreground_ui_elements(max_items: usize) -> Vec<UiElementInfo> {
    win_impl::inspect_foreground_ui_elements(max_items)
}

pub fn inspect_desktop_elements(max_items: usize) -> Vec<UiElementInfo> {
    win_impl::inspect_desktop_elements(max_items)
}

pub fn select_element_by_name(target_name: &str) -> Result<bool, String> {
    win_impl::select_element_by_name(target_name)
}

pub fn find_element_rect_by_name(target_name: &str) -> Option<(i32, i32, i32, i32)> {
    win_impl::find_element_rect_by_name(target_name)
}

pub fn invoke_element_by_name(target_name: &str) -> Result<bool, String> {
    win_impl::invoke_element_by_name(target_name)
}

pub fn try_background_uia_action(target_name: &str, text: Option<&str>) -> Result<bool, String> {
    win_impl::try_background_uia_action(target_name, text)
}

