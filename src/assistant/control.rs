//! Redacted foreground UIA snapshot & bounded SendInput execution (Agent 3).
#![allow(dead_code)]

use std::collections::VecDeque;
use std::time::Duration;

use windows::Win32::Foundation::{HWND as WinHwnd, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_GroupControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuBarControlTypeId, UIA_MenuControlTypeId,
    UIA_MenuItemControlTypeId, UIA_PaneControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_ScrollBarControlTypeId, UIA_SliderControlTypeId, UIA_SpinnerControlTypeId,
    UIA_SplitButtonControlTypeId, UIA_StatusBarControlTypeId, UIA_TabControlTypeId,
    UIA_TabItemControlTypeId, UIA_TableControlTypeId, UIA_TextControlTypeId,
    UIA_TitleBarControlTypeId, UIA_ToolBarControlTypeId, UIA_TreeControlTypeId,
    UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_WindowControlTypeId,
};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_0, VK_A,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_LEFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowRect, IsWindow, IsWindowVisible,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use super::{DesktopAction, MAX_UI_DEPTH, MAX_UI_NODES, UiNode};

const MAX_WAIT_MS: u64 = 2_000;
const MAX_VALUE_CHARS: usize = 80;

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Result<Self, String> {
        // SAFETY: Initializes COM apartment for UIA client calls on the current thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(format!("COM initialization failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances a matching S_OK/S_FALSE CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

pub fn redact_node(mut node: UiNode) -> UiNode {
    if node.is_password {
        node.name = "[REDACTED]".into();
        node.value_preview = None;
    }
    node
}

fn contains_point(x: i32, y: i32, rect: [i32; 4]) -> bool {
    rect[2] > rect[0]
        && rect[3] > rect[1]
        && x >= rect[0]
        && x < rect[2]
        && y >= rect[1]
        && y < rect[3]
}

pub fn validate_target_point(
    x: i32,
    y: i32,
    bounds: [i32; 4],
    own_rect: Option<[i32; 4]>,
) -> Result<(i32, i32), String> {
    if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return Err(format!("invalid empty target bounds: {bounds:?}"));
    }
    if let Some(own) = own_rect
        && contains_point(x, y, own)
    {
        return Err("target point falls inside INV Island window".into());
    }
    let cx = x.clamp(bounds[0], bounds[2] - 1);
    let cy = y.clamp(bounds[1], bounds[3] - 1);
    if let Some(own) = own_rect
        && contains_point(cx, cy, own)
    {
        return Err("clamped target point falls inside INV Island window".into());
    }
    Ok((cx, cy))
}

const ROLE_MAP: &[(windows::Win32::UI::Accessibility::UIA_CONTROLTYPE_ID, &str)] = &[
    (UIA_ButtonControlTypeId, "Button"),
    (UIA_CheckBoxControlTypeId, "CheckBox"),
    (UIA_ComboBoxControlTypeId, "ComboBox"),
    (UIA_DocumentControlTypeId, "Document"),
    (UIA_EditControlTypeId, "Edit"),
    (UIA_GroupControlTypeId, "Group"),
    (UIA_HyperlinkControlTypeId, "Hyperlink"),
    (UIA_ImageControlTypeId, "Image"),
    (UIA_ListControlTypeId, "List"),
    (UIA_ListItemControlTypeId, "ListItem"),
    (UIA_MenuControlTypeId, "Menu"),
    (UIA_MenuBarControlTypeId, "MenuBar"),
    (UIA_MenuItemControlTypeId, "MenuItem"),
    (UIA_PaneControlTypeId, "Pane"),
    (UIA_RadioButtonControlTypeId, "RadioButton"),
    (UIA_ScrollBarControlTypeId, "ScrollBar"),
    (UIA_SliderControlTypeId, "Slider"),
    (UIA_SpinnerControlTypeId, "Spinner"),
    (UIA_SplitButtonControlTypeId, "SplitButton"),
    (UIA_StatusBarControlTypeId, "StatusBar"),
    (UIA_TabControlTypeId, "Tab"),
    (UIA_TabItemControlTypeId, "TabItem"),
    (UIA_TableControlTypeId, "Table"),
    (UIA_TextControlTypeId, "Text"),
    (UIA_TitleBarControlTypeId, "TitleBar"),
    (UIA_ToolBarControlTypeId, "ToolBar"),
    (UIA_TreeControlTypeId, "Tree"),
    (UIA_TreeItemControlTypeId, "TreeItem"),
    (UIA_WindowControlTypeId, "Window"),
];

fn control_role(elem: &IUIAutomationElement) -> String {
    // SAFETY: Queries standard UIA control type and fallback localized role string.
    unsafe {
        if let Ok(ct) = elem.CurrentControlType()
            && let Some(&(_, name)) = ROLE_MAP.iter().find(|&&(id, _)| id == ct)
        {
            return name.to_string();
        }
        elem.CurrentLocalizedControlType()
            .ok()
            .map(|b| b.to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Control".into())
    }
}

fn truncate_preview(text: String) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let mut out: String = text.chars().take(MAX_VALUE_CHARS).collect();
    if text.chars().count() > MAX_VALUE_CHARS {
        out.push_str("...");
    }
    Some(out)
}

fn read_node(elem: &IUIAutomationElement) -> Option<(UiNode, bool)> {
    // SAFETY: Reads UIA properties from a valid COM automation element reference.
    unsafe {
        let is_offscreen = elem.CurrentIsOffscreen().is_ok_and(|b| b.as_bool());
        let rect = elem.CurrentBoundingRectangle().ok()?;
        let is_password = elem.CurrentIsPassword().is_ok_and(|b| b.as_bool());
        let enabled = elem.CurrentIsEnabled().ok().is_none_or(|b| b.as_bool());
        let name = if is_password {
            String::new()
        } else {
            elem.CurrentName()
                .map(|b| b.to_string())
                .unwrap_or_default()
        };
        let value_preview = if is_password {
            None
        } else {
            elem.GetCurrentPattern(UIA_ValuePatternId)
                .ok()
                .and_then(|u| u.cast::<IUIAutomationValuePattern>().ok())
                .and_then(|vp| vp.CurrentValue().ok())
                .and_then(|b| truncate_preview(b.to_string()))
        };
        let node = redact_node(UiNode {
            name,
            role: control_role(elem),
            bounds: [rect.left, rect.top, rect.right, rect.bottom],
            enabled,
            is_password,
            value_preview,
        });
        Some((node, is_offscreen))
    }
}

pub fn capture_foreground_uia(exclude_hwnd: isize) -> Result<Vec<UiNode>, String> {
    // SAFETY: Queries current foreground HWND and checks window validity.
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() || fg as isize == exclude_hwnd || unsafe { IsWindow(fg) } == 0 {
        return Ok(Vec::new());
    }
    let _com = ComGuard::init()?;
    // SAFETY: COM is initialized on this thread; UIA interfaces are ref-counted.
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("IUIAutomation creation failed: {e}"))?;
    let root = unsafe { automation.ElementFromHandle(WinHwnd(fg)) }
        .map_err(|e| format!("ElementFromHandle failed: {e}"))?;
    let walker = unsafe { automation.ControlViewWalker() }
        .or_else(|_| unsafe { automation.RawViewWalker() })
        .map_err(|e| format!("UIA tree walker failed: {e}"))?;

    let mut nodes = Vec::new();
    let mut queue = VecDeque::from([(root, 0usize)]);
    let mut visited = 0usize;
    const MAX_VISITED: usize = MAX_UI_NODES * 10;

    while let Some((elem, depth)) = queue.pop_front() {
        if nodes.len() >= MAX_UI_NODES || visited >= MAX_VISITED {
            break;
        }
        visited += 1;
        let offscreen = if let Some((node, is_offscreen)) = read_node(&elem) {
            if !is_offscreen && node.bounds[2] > node.bounds[0] && node.bounds[3] > node.bounds[1] {
                nodes.push(node);
            }
            is_offscreen
        } else {
            false
        };
        if (depth > 0 && offscreen) || depth >= MAX_UI_DEPTH || nodes.len() >= MAX_UI_NODES {
            continue;
        }
        // SAFETY: Navigates child and sibling COM references via UIA tree walker.
        if let Ok(mut child) = unsafe { walker.GetFirstChildElement(&elem) } {
            let mut siblings = 0usize;
            while siblings < MAX_UI_NODES * 2 && visited + queue.len() < MAX_VISITED {
                siblings += 1;
                queue.push_back((child.clone(), depth + 1));
                let Ok(next) = (unsafe { walker.GetNextSiblingElement(&child) }) else {
                    break;
                };
                child = next;
            }
        }
    }
    Ok(nodes)
}

fn normalize_virtual_point(x: i32, y: i32, bounds: [i32; 4]) -> Result<(i32, i32), String> {
    if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return Err(format!("invalid virtual desktop bounds: {bounds:?}"));
    }
    let vw = i64::from(bounds[2]) - i64::from(bounds[0]);
    let vh = i64::from(bounds[3]) - i64::from(bounds[1]);
    let rx = (i64::from(x) - i64::from(bounds[0])).clamp(0, vw - 1);
    let ry = (i64::from(y) - i64::from(bounds[1])).clamp(0, vh - 1);
    let dx = if vw <= 1 {
        0
    } else {
        ((rx * 65_535 + (vw - 1) / 2) / (vw - 1)).clamp(0, 65_535) as i32
    };
    let dy = if vh <= 1 {
        0
    } else {
        ((ry * 65_535 + (vh - 1) / 2) / (vh - 1)).clamp(0, 65_535) as i32
    };
    Ok((dx, dy))
}

fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_input(vk: VIRTUAL_KEY, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

const KEY_MAP: &[(&str, VIRTUAL_KEY)] = &[
    ("ctrl", VK_CONTROL),
    ("control", VK_CONTROL),
    ("alt", VK_MENU),
    ("menu", VK_MENU),
    ("shift", VK_SHIFT),
    ("win", VK_LWIN),
    ("lwin", VK_LWIN),
    ("super", VK_LWIN),
    ("meta", VK_LWIN),
    ("enter", VK_RETURN),
    ("return", VK_RETURN),
    ("tab", VK_TAB),
    ("esc", VK_ESCAPE),
    ("escape", VK_ESCAPE),
    ("space", VK_SPACE),
    ("backspace", VK_BACK),
    ("back", VK_BACK),
    ("delete", VK_DELETE),
    ("del", VK_DELETE),
    ("home", VK_HOME),
    ("end", VK_END),
    ("pageup", VK_PRIOR),
    ("pgup", VK_PRIOR),
    ("pagedown", VK_NEXT),
    ("pgdn", VK_NEXT),
    ("up", VK_UP),
    ("down", VK_DOWN),
    ("left", VK_LEFT),
    ("right", VK_RIGHT),
];

fn parse_virtual_key(token: &str) -> Result<VIRTUAL_KEY, String> {
    let norm = token.trim().to_ascii_lowercase();
    if let Some(&(_, vk)) = KEY_MAP.iter().find(|&&(name, _)| name == norm) {
        return Ok(vk);
    }
    if norm.len() == 1 {
        let b = norm.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Ok(VK_A + u16::from(b - b'a'));
        }
        if b.is_ascii_digit() {
            return Ok(VK_0 + u16::from(b - b'0'));
        }
    }
    if let Some(rest) = norm.strip_prefix('f')
        && let Ok(n) = rest.parse::<u16>()
        && (1..=12).contains(&n)
    {
        return Ok(VK_F1 + (n - 1));
    }
    Err(format!("unsupported shortcut key: {token}"))
}

fn pointer_pos(
    x: i32,
    y: i32,
    monitor_bounds: [i32; 4],
    virtual_bounds: [i32; 4],
    own_rect: Option<[i32; 4]>,
) -> Result<(i32, i32), String> {
    let (cx, cy) = validate_target_point(x, y, monitor_bounds, own_rect)?;
    normalize_virtual_point(cx, cy, virtual_bounds)
}

pub fn build_inputs_for_action_in_desktop(
    action: &DesktopAction,
    monitor_bounds: [i32; 4],
    virtual_bounds: [i32; 4],
    own_rect: Option<[i32; 4]>,
) -> Result<Vec<INPUT>, String> {
    let move_flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    match action {
        DesktopAction::Click { x, y } => {
            let (dx, dy) = pointer_pos(*x, *y, monitor_bounds, virtual_bounds, own_rect)?;
            Ok(vec![
                mouse_input(dx, dy, 0, move_flags),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTDOWN),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP),
            ])
        }
        DesktopAction::DoubleClick { x, y } => {
            let (dx, dy) = pointer_pos(*x, *y, monitor_bounds, virtual_bounds, own_rect)?;
            Ok(vec![
                mouse_input(dx, dy, 0, move_flags),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTDOWN),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTDOWN),
                mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP),
            ])
        }
        DesktopAction::Scroll { x, y, delta_y } => {
            let (dx, dy) = pointer_pos(*x, *y, monitor_bounds, virtual_bounds, own_rect)?;
            Ok(vec![
                mouse_input(dx, dy, 0, move_flags),
                mouse_input(0, 0, *delta_y as u32, MOUSEEVENTF_WHEEL),
            ])
        }
        DesktopAction::TypeText { text } => {
            let mut out = Vec::with_capacity(text.len() * 2);
            for unit in text.encode_utf16() {
                out.push(key_input(0, unit, KEYEVENTF_UNICODE));
                out.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
            Ok(out)
        }
        DesktopAction::Shortcut { keys } => {
            if keys.is_empty() {
                return Err("shortcut keys cannot be empty".into());
            }
            let vks: Vec<VIRTUAL_KEY> = keys
                .iter()
                .map(|k| parse_virtual_key(k))
                .collect::<Result<_, _>>()?;
            let mut out = Vec::with_capacity(vks.len() * 2);
            for &vk in &vks {
                out.push(key_input(vk, 0, 0));
            }
            for &vk in vks.iter().rev() {
                out.push(key_input(vk, 0, KEYEVENTF_KEYUP));
            }
            Ok(out)
        }
        DesktopAction::WaitMs { .. } => Ok(Vec::new()),
    }
}

pub fn build_inputs_for_action(
    action: &DesktopAction,
    monitor_bounds: [i32; 4],
    own_rect: Option<[i32; 4]>,
) -> Result<Vec<INPUT>, String> {
    build_inputs_for_action_in_desktop(action, monitor_bounds, monitor_bounds, own_rect)
}

fn virtual_desktop_bounds() -> Option<[i32; 4]> {
    // SAFETY: GetSystemMetrics queries virtual desktop origin and extent.
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        (width > 0 && height > 0).then_some([left, top, left + width, top + height])
    }
}

fn window_rect_if_visible(hwnd_isize: isize) -> Option<[i32; 4]> {
    if hwnd_isize == 0 {
        return None;
    }
    let hwnd = hwnd_isize as HWND;
    // SAFETY: Checks HWND validity/visibility before reading its screen rectangle.
    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        (rect.right > rect.left && rect.bottom > rect.top).then_some([
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        ])
    }
}

pub fn execute_action(
    action: &DesktopAction,
    exclude_hwnd: isize,
    monitor_bounds: [i32; 4],
) -> Result<(), String> {
    if let DesktopAction::WaitMs { ms } = *action {
        std::thread::sleep(Duration::from_millis(ms.min(MAX_WAIT_MS)));
        return Ok(());
    }
    let own_rect = window_rect_if_visible(exclude_hwnd);
    let virtual_bounds = virtual_desktop_bounds().unwrap_or(monitor_bounds);
    let inputs =
        build_inputs_for_action_in_desktop(action, monitor_bounds, virtual_bounds, own_rect)?;
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: Passes a valid contiguous slice of initialized INPUT structs to SendInput.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        return Err(format!(
            "SendInput sent {sent} of {} events: {}",
            inputs.len(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_node_wipes_password_fields() {
        let secret = redact_node(UiNode {
            name: "s3cr3t".into(),
            role: "Edit".into(),
            bounds: [10, 20, 110, 50],
            enabled: true,
            is_password: true,
            value_preview: Some("hunter2".into()),
        });
        assert_eq!(secret.name, "[REDACTED]");
        assert_eq!(secret.value_preview, None);
        assert!(secret.is_password);

        let public = redact_node(UiNode {
            name: "Search".into(),
            role: "Edit".into(),
            bounds: [10, 20, 110, 50],
            enabled: true,
            is_password: false,
            value_preview: Some("rust".into()),
        });
        assert_eq!(public.name, "Search");
        assert_eq!(public.value_preview.as_deref(), Some("rust"));
    }

    #[test]
    fn validate_target_point_rejects_own_rect_and_clamps_bounds() {
        let monitor = [0, 0, 1920, 1080];
        let own = Some([800, 10, 1120, 60]);
        assert!(validate_target_point(960, 30, monitor, own).is_err());
        assert_eq!(
            validate_target_point(2500, 1500, monitor, own).unwrap(),
            (1919, 1079)
        );
        assert_eq!(
            validate_target_point(-50, -10, monitor, own).unwrap(),
            (0, 0)
        );
        assert!(validate_target_point(10, 10, [100, 100, 100, 200], None).is_err());
        assert!(validate_target_point(960, -20, monitor, Some([0, 0, 1920, 20])).is_err());
    }

    #[test]
    fn build_inputs_for_mouse_actions() {
        let mon = [0, 0, 1920, 1080];
        let click =
            build_inputs_for_action(&DesktopAction::Click { x: 0, y: 0 }, mon, None).unwrap();
        assert_eq!(click.len(), 3);
        unsafe {
            assert_eq!(click[0].r#type, INPUT_MOUSE);
            assert_eq!(
                click[0].Anonymous.mi.dwFlags,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK
            );
            assert_eq!((click[0].Anonymous.mi.dx, click[0].Anonymous.mi.dy), (0, 0));
            assert_eq!(click[1].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTDOWN);
            assert_eq!(click[2].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
        }

        let dbl =
            build_inputs_for_action(&DesktopAction::DoubleClick { x: 1919, y: 1079 }, mon, None)
                .unwrap();
        assert_eq!(dbl.len(), 5);
        unsafe {
            assert_eq!(
                (dbl[0].Anonymous.mi.dx, dbl[0].Anonymous.mi.dy),
                (65_535, 65_535)
            );
            assert_eq!(dbl[3].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTDOWN);
            assert_eq!(dbl[4].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
        }

        let scroll = build_inputs_for_action(
            &DesktopAction::Scroll {
                x: 500,
                y: 400,
                delta_y: -120,
            },
            mon,
            None,
        )
        .unwrap();
        assert_eq!(scroll.len(), 2);
        unsafe {
            assert_eq!(scroll[1].Anonymous.mi.dwFlags, MOUSEEVENTF_WHEEL);
            assert_eq!(scroll[1].Anonymous.mi.mouseData, (-120i32) as u32);
        }

        let vmon = build_inputs_for_action_in_desktop(
            &DesktopAction::Click { x: -1, y: 0 },
            [-1920, 0, 0, 1080],
            [-1920, 0, 1920, 1080],
            None,
        )
        .unwrap();
        unsafe {
            assert_eq!(
                (vmon[0].Anonymous.mi.dx, vmon[0].Anonymous.mi.dy),
                (32_759, 0)
            );
        }
    }

    #[test]
    fn build_inputs_for_type_text_and_shortcut() {
        let mon = [0, 0, 1920, 1080];
        let text = build_inputs_for_action(
            &DesktopAction::TypeText {
                text: "a🚀".into()
            },
            mon,
            None,
        )
        .unwrap();
        assert_eq!(text.len(), 6);
        let units: Vec<u16> = "a🚀".encode_utf16().collect();
        for (i, &u) in units.iter().enumerate() {
            unsafe {
                assert_eq!(text[i * 2].r#type, INPUT_KEYBOARD);
                assert_eq!(text[i * 2].Anonymous.ki.wScan, u);
                assert_eq!(text[i * 2].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
                assert_eq!(text[i * 2 + 1].Anonymous.ki.wScan, u);
                assert_eq!(
                    text[i * 2 + 1].Anonymous.ki.dwFlags,
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                );
            }
        }

        let shortcut = build_inputs_for_action(
            &DesktopAction::Shortcut {
                keys: vec!["ctrl".into(), "shift".into(), "f5".into()],
            },
            mon,
            None,
        )
        .unwrap();
        assert_eq!(shortcut.len(), 6);
        unsafe {
            let expected = [
                VK_CONTROL,
                VK_SHIFT,
                VK_F1 + 4,
                VK_F1 + 4,
                VK_SHIFT,
                VK_CONTROL,
            ];
            for (i, &vk) in expected.iter().enumerate() {
                assert_eq!(shortcut[i].r#type, INPUT_KEYBOARD);
                assert_eq!(shortcut[i].Anonymous.ki.wVk, vk);
                assert_eq!(
                    shortcut[i].Anonymous.ki.dwFlags,
                    if i >= 3 { KEYEVENTF_KEYUP } else { 0 }
                );
            }
        }
        assert!(
            build_inputs_for_action(
                &DesktopAction::Shortcut {
                    keys: vec!["unknown_key".into()]
                },
                mon,
                None
            )
            .is_err()
        );
    }
}
