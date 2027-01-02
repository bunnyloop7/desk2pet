use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use pet_core::{
    covers_work_area, dock_rect_from, logical_frames, physical_to_logical, DisplayInfo,
    PhysicalDisplay, Rect, WindowSnapshot,
};
use serde_json::{json, Value};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWM_CLOAKED_SHELL,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW,
    DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, ABM_GETSTATE, ABM_GETTASKBARPOS, ABS_AUTOHIDE,
    APPBARDATA,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EnumChildWindows, EnumWindows, GetClassNameW,
    GetLayeredWindowAttributes, GetWindow, GetWindowDisplayAffinity, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SetWindowDisplayAffinity,
    EDD_GET_DEVICE_INTERFACE_NAME, GWL_EXSTYLE, GW_OWNER, LWA_ALPHA, MONITORINFOF_PRIMARY,
    WDA_EXCLUDEFROMCAPTURE, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_OVERLAPPED,
};

use crate::report::Capture;

static LAYOUT: OnceLock<Layout> = OnceLock::new();

const BASE_DPI: f32 = 96.0;
const MAXIMIZED_TOLERANCE: f32 = 8.0;
const SHELL_CLASSES: [&str; 4] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
];

fn enable_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn to_rect(rect: RECT) -> Rect {
    Rect::new(
        rect.left as f32,
        rect.top as f32,
        (rect.right - rect.left) as f32,
        (rect.bottom - rect.top) as f32,
    )
}

fn wide_text(buffer: &[u16]) -> String {
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _context: HDC,
    _area: *mut RECT,
    list: LPARAM,
) -> i32 {
    (*(list as *mut Vec<HMONITOR>)).push(monitor);
    1
}

unsafe extern "system" fn collect_window(window: HWND, list: LPARAM) -> i32 {
    (*(list as *mut Vec<HWND>)).push(window);
    1
}

fn top_level_windows() -> Result<Vec<HWND>, String> {
    let mut windows: Vec<HWND> = Vec::new();
    let ok = unsafe { EnumWindows(Some(collect_window), &mut windows as *mut _ as LPARAM) };
    if ok == 0 {
        return Err(format!("EnumWindows failed: {}", unsafe { GetLastError() }));
    }
    Ok(windows)
}

struct Monitor {
    display_id: String,
    frame: Rect,
    work_area: Rect,
    scale: f32,
    refresh_hz: f32,
    is_primary: bool,
}

fn monitor_info(monitor: HMONITOR) -> Option<Monitor> {
    unsafe {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) == 0 {
            return None;
        }
        let device_name = info.szDevice.as_ptr();
        let mut device: DISPLAY_DEVICEW = zeroed();
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        let stable =
            EnumDisplayDevicesW(device_name, 0, &mut device, EDD_GET_DEVICE_INTERFACE_NAME) != 0;
        let display_id = Some(wide_text(&device.DeviceID))
            .filter(|id| stable && !id.is_empty())
            .unwrap_or_else(|| wide_text(&info.szDevice));
        let mut mode: DEVMODEW = zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        let refresh_hz = if EnumDisplaySettingsW(device_name, ENUM_CURRENT_SETTINGS, &mut mode) != 0
        {
            mode.dmDisplayFrequency as f32
        } else {
            60.0
        };
        let (mut dpi_x, mut dpi_y) = (0, 0);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) >= 0 {
            dpi_x as f32 / BASE_DPI
        } else {
            1.0
        };
        Some(Monitor {
            display_id,
            frame: to_rect(info.monitorInfo.rcMonitor),
            work_area: to_rect(info.monitorInfo.rcWork),
            scale,
            refresh_hz,
            is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        })
    }
}

fn monitors() -> Result<Vec<Monitor>, String> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            &mut handles as *mut _ as LPARAM,
        );
    }
    let monitors: Vec<Monitor> = handles.into_iter().filter_map(monitor_info).collect();
    if monitors.is_empty() {
        return Err("no displays found".to_string());
    }
    Ok(monitors)
}

fn taskbar_rects(windows: &[HWND]) -> Vec<Rect> {
    unsafe {
        let mut data: APPBARDATA = zeroed();
        data.cbSize = size_of::<APPBARDATA>() as u32;
        if SHAppBarMessage(ABM_GETSTATE, &mut data) & ABS_AUTOHIDE as usize != 0 {
            return Vec::new();
        }
        let mut bars = Vec::new();
        if SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) != 0 {
            bars.push(to_rect(data.rc));
        }
        for &window in windows {
            if IsWindowVisible(window) == 0 {
                continue;
            }
            if matches!(
                class_name(window).as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                if let Some(rect) = physical_bounds(window) {
                    if !bars.iter().any(|existing| {
                        (existing.x - rect.x).abs() < 2.0
                            && (existing.y - rect.y).abs() < 2.0
                            && (existing.width - rect.width).abs() < 2.0
                            && (existing.height - rect.height).abs() < 2.0
                    }) {
                        bars.push(rect);
                    }
                }
            }
        }
        bars
    }
}

unsafe fn dwm_attribute<T>(window: HWND, attribute: i32, out: &mut T) -> bool {
    DwmGetWindowAttribute(
        window,
        attribute as u32,
        (out as *mut T).cast::<c_void>(),
        size_of::<T>() as u32,
    ) >= 0
}

fn cloak_state(window: HWND) -> u32 {
    let mut cloaked = 0u32;
    unsafe {
        if !dwm_attribute(window, DWMWA_CLOAKED, &mut cloaked) {
            return 0;
        }
    }
    cloaked
}

fn extended_frame(window: HWND) -> Option<Rect> {
    unsafe {
        let mut rect: RECT = zeroed();
        dwm_attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect).then(|| to_rect(rect))
    }
}

fn physical_bounds(window: HWND) -> Option<Rect> {
    extended_frame(window).or_else(|| unsafe {
        let mut rect: RECT = zeroed();
        (GetWindowRect(window, &mut rect) != 0).then(|| to_rect(rect))
    })
}

fn process_name(pid: u32) -> String {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    unsafe {
        GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32);
    }
    wide_text(&buffer)
}

fn window_alpha(window: HWND, ex_style: u32) -> f32 {
    if ex_style & WS_EX_LAYERED == 0 {
        return 1.0;
    }
    let (mut key, mut alpha, mut flags) = (0, 0u8, 0);
    let read = unsafe { GetLayeredWindowAttributes(window, &mut key, &mut alpha, &mut flags) } != 0;
    if read && flags & LWA_ALPHA != 0 {
        f32::from(alpha) / 255.0
    } else {
        1.0
    }
}

struct Layout {
    physical: Vec<PhysicalDisplay>,
    logical: Vec<Rect>,
}

impl Layout {
    fn new(monitors: &[Monitor]) -> Self {
        let physical: Vec<PhysicalDisplay> = monitors
            .iter()
            .map(|m| PhysicalDisplay {
                frame: m.frame,
                scale_factor: m.scale,
                is_primary: m.is_primary,
            })
            .collect();
        let logical = logical_frames(&physical);
        Self { physical, logical }
    }

    fn convert(&self, rect: Rect) -> Rect {
        physical_to_logical(&rect, &self.physical, &self.logical)
    }
}

fn displays(
    monitors: &[Monitor],
    layout: &Layout,
    bars: &[Rect],
) -> (Vec<DisplayInfo>, Option<pet_core::DockSource>) {
    let mut dock_source = None;
    let displays = monitors
        .iter()
        .zip(&layout.logical)
        .map(|(monitor, &frame)| {
            let dock = dock_rect_from(&monitor.frame, &monitor.work_area, bars);
            if let Some((_, source)) = dock {
                dock_source = Some(source);
            }
            DisplayInfo {
                display_id: monitor.display_id.clone(),
                frame,
                work_area: layout.convert(monitor.work_area),
                dock_rect: dock.map(|(rect, _)| layout.convert(rect)),
                scale_factor: monitor.scale,
                refresh_hz: monitor.refresh_hz,
                is_primary: monitor.is_primary,
                notch_inset_top: 0.0,
            }
        })
        .collect();
    (displays, dock_source)
}

unsafe extern "system" fn collect_child_window(window: HWND, list: LPARAM) -> i32 {
    let children = &mut *(list as *mut Vec<HWND>);
    if children.len() >= 48 {
        return 0;
    }
    if IsWindowVisible(window) != 0 {
        children.push(window);
    }
    1
}

fn child_boxes(parent: HWND, parent_bounds: Rect, layout: &Layout) -> Vec<Rect> {
    let mut children: Vec<HWND> = Vec::new();
    unsafe {
        EnumChildWindows(
            parent,
            Some(collect_child_window),
            &mut children as *mut _ as LPARAM,
        );
    }
    let mut boxes = Vec::new();
    for child in children {
        if boxes.len() >= 18 {
            break;
        }
        let Some(raw) = physical_bounds(child) else {
            continue;
        };
        let bounds = layout.convert(raw);
        let inside = bounds.left() >= parent_bounds.left() - 2.0
            && bounds.top() >= parent_bounds.top() - 2.0
            && bounds.right() <= parent_bounds.right() + 2.0
            && bounds.bottom() <= parent_bounds.bottom() + 2.0;
        let distinct = (parent_bounds.width - bounds.width).abs() >= 16.0
            || (parent_bounds.height - bounds.height).abs() >= 16.0;
        let duplicate = boxes.iter().any(|prev: &Rect| {
            (prev.x - bounds.x).abs() < 12.0
                && (prev.y - bounds.y).abs() < 12.0
                && (prev.width - bounds.width).abs() < 12.0
                && (prev.height - bounds.height).abs() < 12.0
        });
        if inside && distinct && !duplicate && bounds.width >= 80.0 && bounds.height >= 48.0 {
            boxes.push(bounds);
        }
    }
    boxes
}

fn snapshot_window(
    window: HWND,
    z_order: usize,
    layout: &Layout,
    displays: &[DisplayInfo],
) -> WindowSnapshot {
    let mut pid = 0;
    let (visible, ex_style, owner) = unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        (
            IsWindowVisible(window) != 0,
            GetWindowLongW(window, GWL_EXSTYLE) as u32,
            GetWindow(window, GW_OWNER),
        )
    };
    let cloaked = cloak_state(window);
    let bounds = layout.convert(physical_bounds(window).unwrap_or_default());
    let alpha = window_alpha(window, ex_style);
    let app_window = ex_style & WS_EX_APPWINDOW != 0;
    let shell = SHELL_CLASSES.contains(&class_name(window).as_str());
    let click_through = WS_EX_TRANSPARENT | WS_EX_LAYERED;
    let is_click_through = ex_style & click_through == click_through;
    let covers_screen = displays
        .iter()
        .any(|d| bounds.overlap_area(&d.frame) >= d.frame.width * d.frame.height);
    let is_regular_window = ex_style & WS_EX_TOOLWINDOW == 0
        && (app_window || (owner.is_null() && ex_style & WS_EX_NOACTIVATE == 0))
        && !shell;
    let is_floating_panel = !is_regular_window
        && !shell
        && visible
        && cloaked == 0
        && !is_click_through
        && !covers_screen
        && pid != std::process::id()
        && alpha >= 0.5
        && bounds.width >= pet_core::MIN_BOX_WIDTH
        && bounds.height >= pet_core::MIN_BOX_HEIGHT;
    WindowSnapshot {
        id: window as usize as u64,
        owner_name: if visible {
            process_name(pid)
        } else {
            String::new()
        },
        bounds,
        z_order,
        is_visible: visible,
        is_minimized: unsafe { IsIconic(window) } != 0,
        is_maximized: unsafe { IsZoomed(window) } != 0
            || covers_work_area(&bounds, displays, MAXIMIZED_TOLERANCE),
        is_transparent: alpha < pet_core::MIN_VISIBLE_ALPHA,
        alpha,
        is_click_through,
        is_on_current_desktop: cloaked & DWM_CLOAKED_SHELL == 0,
        is_self: pid == std::process::id(),
        is_regular_app: is_regular_window || is_floating_panel,
        is_cloaked: cloaked != 0,
        is_box: is_floating_panel,
        parent_window_id: None,
    }
}

pub fn capture() -> Result<Capture, String> {
    enable_dpi_awareness();
    let monitors = monitors()?;
    let layout = LAYOUT.get_or_init(|| Layout::new(&monitors));
    let handles = top_level_windows()?;
    let bars = taskbar_rects(&handles);
    let (displays, dock_source) = displays(&monitors, layout, &bars);
    let mut windows: Vec<WindowSnapshot> = handles
        .iter()
        .enumerate()
        .map(|(z_order, &window)| snapshot_window(window, z_order, layout, &displays))
        .collect();
    let mut inspected = 0;
    let mut extra = Vec::new();
    for (&hwnd, snap) in handles.iter().zip(windows.iter()) {
        if inspected >= 2 {
            break;
        }
        if snap.is_visible
            && !snap.is_minimized
            && !snap.is_cloaked
            && !snap.is_self
            && snap.is_regular_app
            && !snap.is_box
            && snap.bounds.width >= pet_core::MIN_PERCH_WIDTH
            && snap.bounds.height >= pet_core::MIN_PERCH_HEIGHT
        {
            inspected += 1;
            for (idx, bounds) in child_boxes(hwnd, snap.bounds, layout)
                .into_iter()
                .enumerate()
            {
                extra.push(WindowSnapshot {
                    id: (1u64 << 62) | ((snap.id & 0x0fff_ffff) << 12) | (idx as u64 + 1),
                    owner_name: snap.owner_name.clone(),
                    bounds,
                    z_order: snap.z_order,
                    is_visible: true,
                    is_minimized: false,
                    is_maximized: false,
                    is_transparent: false,
                    alpha: 1.0,
                    is_click_through: false,
                    is_on_current_desktop: true,
                    is_self: false,
                    is_regular_app: true,
                    is_cloaked: false,
                    is_box: true,
                    parent_window_id: Some(snap.id),
                });
            }
        }
    }
    windows.extend(extra);
    Ok(Capture {
        displays,
        windows,
        dock_source,
        menu_bar_visible: true,
    })
}

pub fn window_bounds(id: u64) -> Option<Rect> {
    let window = id as usize as HWND;
    let on_screen = unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 };
    if !on_screen || cloak_state(window) != 0 {
        return None;
    }
    Some(LAYOUT.get()?.convert(physical_bounds(window)?))
}

pub fn notification_state() -> Result<i32, String> {
    let mut state = 0;
    let result = unsafe { SHQueryUserNotificationState(&mut state) };
    if result < 0 {
        return Err(format!("SHQueryUserNotificationState failed: {result:#x}"));
    }
    Ok(state)
}

fn display_affinity_check() -> Value {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    unsafe {
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_OVERLAPPED,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return json!({ "supported": false, "error": GetLastError() });
        }
        let set = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) != 0;
        let error = (!set).then(|| GetLastError());
        let mut affinity = 0;
        let read = GetWindowDisplayAffinity(window, &mut affinity) != 0;
        DestroyWindow(window);
        json!({
            "supported": set && read && affinity == WDA_EXCLUDEFROMCAPTURE,
            "error": error,
        })
    }
}

fn hotkey_check() -> Value {
    let results: Vec<Value> = [("Ctrl+Alt+P", b'P'), ("Ctrl+Alt+H", b'H')]
        .into_iter()
        .enumerate()
        .map(|(index, (combo, key))| {
            let id = index as i32 + 1;
            let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let registered =
                unsafe { RegisterHotKey(null_mut(), id, modifiers, u32::from(key)) } != 0;
            let error = (!registered).then(|| unsafe { GetLastError() });
            if registered {
                unsafe {
                    UnregisterHotKey(null_mut(), id);
                }
            }
            json!({ "combo": combo, "registered": registered, "error": error })
        })
        .collect();
    Value::Array(results)
}

pub fn m0_check() -> Result<Value, String> {
    enable_dpi_awareness();
    let windows = top_level_windows()?;
    let visible: Vec<HWND> = windows
        .iter()
        .copied()
        .filter(|&w| unsafe { IsWindowVisible(w) } != 0)
        .collect();
    let cloaked = visible.iter().filter(|&&w| cloak_state(w) != 0).count();
    let framed = visible
        .iter()
        .filter(|&&w| extended_frame(w).is_some())
        .count();
    Ok(json!({
        "command": "windows-m0-check",
        "platform": "windows",
        "status": "ok",
        "enum_windows": {
            "total": windows.len(),
            "visible": visible.len(),
            "cloaked": cloaked,
        },
        "extended_frame_bounds": {
            "queried": visible.len(),
            "succeeded": framed,
        },
        "notification_state": notification_state()?,
        "display_affinity": display_affinity_check(),
        "hotkeys": hotkey_check(),
    }))
}
