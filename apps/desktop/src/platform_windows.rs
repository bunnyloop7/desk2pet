use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use pet_core::{
    covers_work_area, dock_rect_from, logical_frames, physical_to_logical, DisplayInfo,
    FullscreenSignal, InputEvent, PhysicalDisplay, PlatformConvention, Point, Rect, StepOutput,
    TrackedWindowEvent, WindowSnapshot, WindowsFullscreenSignal, FRAME_MS, MIN_VISIBLE_ALPHA,
};
use pet_render::{rasterize_frame, rasterize_frame_at, PetVisualFrame};
use windows_sys::Win32::Foundation::{
    CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWM_CLOAKED_SHELL,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayDevicesW,
    EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, GetStockObject, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH, BLENDFUNCTION,
    DEVMODEW, DIB_RGB_COLORS, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, HBITMAP, HDC, HGDIOBJ,
    HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::SystemServices::TIME_ZONE_ID_DAYLIGHT;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, RegisterHotKey, ReleaseCapture, SetCapture,
    UnregisterHotKey, LASTINPUTINFO, MOD_NOREPEAT, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, SHBrowseForFolderW, SHGetPathFromIDListW, SHQueryUserNotificationState,
    Shell_NotifyIconW, ABM_GETSTATE, ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA,
    BIF_RETURNONLYFSDIRS, BROWSEINFOW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, EnumChildWindows, EnumWindows, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetLayeredWindowAttributes, GetMenuItemCount, GetMessagePos,
    GetSystemMetrics, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed, LoadCursorW, LoadIconW, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TrackPopupMenuEx, TranslateMessage, UpdateLayeredWindow,
    EDD_GET_DEVICE_INTERFACE_NAME, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    GWL_EXSTYLE, GW_OWNER, HMENU, HWND_TOPMOST, IDC_HAND, IDI_APPLICATION, LWA_ALPHA,
    MA_NOACTIVATE, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_STRING, MONITORINFOF_PRIMARY, MSG,
    MWMO_INPUTAVAILABLE, OBJID_WINDOW, PBT_APMRESUMEAUTOMATIC, PM_REMOVE, QS_ALLINPUT,
    SM_SWAPBUTTON, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NULL, WM_POWERBROADCAST,
    WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::backend::{
    CursorSample, HotkeyId, HotkeyRegistrationResult, MenuAction, PlatformBackend,
    PlatformEnvironment, PlatformEvent,
};
use crate::menu::MenuItem;
use crate::menu_dispatch::{build_menu, MenuCommands, MenuSink};
use crate::native::{
    convert_pixels, hit_rect, logical_to_physical, picture_rect, raster_side, snap_picture,
    sprite_hit_rect, NativeShell, RenderGate,
};
use crate::shortcut::parse_shortcut;

const BASE_DPI: f32 = 96.0;
const MAXIMIZED_TOLERANCE: f32 = 8.0;
const SHELL_CLASSES: [&str; 4] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
];
const SUMMON_ID: i32 = 1;
const HIDE_ID: i32 = 2;
const TRAY_ID: u32 = 1;
const TRAY_MESSAGE: u32 = WM_APP + 2;
const INPUT_ALPHA: u8 = 1;
const INPUT_CLOCK_BASE_MS: u64 = 1 << 40;
const ENVIRONMENT_TTL: Duration = Duration::from_secs(5);
const NOTIFICATION_INTERVAL: Duration = Duration::from_secs(1);
const ACTIVE_WINDOW_INTERVAL: Duration = Duration::from_millis(500);
const MOVE_SAMPLE_MIN: Duration = Duration::from_millis(FRAME_MS);
const MOVE_SAMPLE_MAX: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Signals {
    events: Vec<PlatformEvent>,
    screens_changed: bool,
    front_changed: bool,
    environment_changed: bool,
    watched_window: usize,
    watched_moved: bool,
    captured: bool,
    tray_owner: usize,
    taskbar_created: u32,
}

#[derive(Default)]
struct Menus {
    tray: Option<HMENU>,
    pet: Option<HMENU>,
    commands: MenuCommands,
}

impl Menus {
    fn destroy(self) {
        for menu in [self.tray, self.pet].into_iter().flatten() {
            unsafe {
                DestroyMenu(menu);
            }
        }
    }
}

thread_local! {
    static SIGNALS: RefCell<Signals> = RefCell::default();
    static MENUS: RefCell<Menus> = RefCell::default();
}

fn signal(apply: impl FnOnce(&mut Signals)) {
    SIGNALS.with(|signals| apply(&mut signals.borrow_mut()));
}

fn push(event: PlatformEvent) {
    signal(|signals| signals.events.push(event));
}

fn take_capture() -> bool {
    SIGNALS.with(|signals| std::mem::take(&mut signals.borrow_mut().captured))
}

fn captured() -> bool {
    SIGNALS.with(|signals| signals.borrow().captured)
}

fn tray_owner() -> HWND {
    SIGNALS.with(|signals| signals.borrow().tray_owner) as HWND
}

fn is_taskbar_restart(window: HWND, message: u32) -> bool {
    SIGNALS.with(|signals| {
        let signals = signals.borrow();
        signals.taskbar_created == message && signals.tray_owner == window as usize
    })
}

fn message_point() -> Point {
    let packed = unsafe { GetMessagePos() };
    Point::new(
        f32::from(packed as u16 as i16),
        f32::from((packed >> 16) as u16 as i16),
    )
}

fn tray_data(window: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = TRAY_ID;
    data
}

fn add_tray_icon(window: HWND) -> bool {
    let mut data = tray_data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY_MESSAGE;
    data.hIcon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
    for (slot, unit) in data.szTip.iter_mut().zip(wide("desk2pet")) {
        *slot = unit;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 }
}

// A popup menu only closes on an outside click while its owner is in the foreground, so focus is
// borrowed for the lifetime of the menu and handed back unless the user moved it elsewhere.
unsafe fn show_menu(menu: HMENU) {
    let owner = tray_owner();
    let previous = GetForegroundWindow();
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    SetForegroundWindow(owner);
    let chosen = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        at.x,
        at.y,
        owner,
        null(),
    );
    PostMessageW(owner, WM_NULL, 0, 0);
    if GetForegroundWindow() == owner && !previous.is_null() {
        SetForegroundWindow(previous);
    }
    if let Some(action) = MENUS.with(|menus| menus.borrow().commands.action(chosen as u32)) {
        push(PlatformEvent::MenuAction(action));
    }
}

struct NativeMenus;

impl NativeMenus {
    fn append(menu: HMENU, item: &MenuItem, kind: u32, id: usize) -> bool {
        let mut flags = kind;
        if item.checked {
            flags |= MF_CHECKED;
        }
        if !item.enabled {
            flags |= MF_GRAYED;
        }
        unsafe { AppendMenuW(menu, flags, id, wide(&item.label).as_ptr()) != 0 }
    }
}

impl MenuSink for NativeMenus {
    type Menu = HMENU;

    fn menu(&mut self) -> HMENU {
        unsafe { CreatePopupMenu() }
    }

    fn command(&mut self, menu: &mut HMENU, item: &MenuItem, id: u32) {
        Self::append(*menu, item, MF_STRING, id as usize);
    }

    fn submenu(&mut self, menu: &mut HMENU, item: &MenuItem, child: HMENU) {
        if !Self::append(*menu, item, MF_POPUP, child as usize) {
            unsafe {
                DestroyMenu(child);
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            SetCapture(window);
            signal(|signals| signals.captured = true);
            push(PlatformEvent::PointerDown(message_point()));
        }
        WM_MOUSEMOVE => {
            if captured() {
                push(PlatformEvent::PointerMove(message_point()));
            }
        }
        WM_LBUTTONUP => {
            if take_capture() {
                ReleaseCapture();
            }
            push(PlatformEvent::PointerUp(message_point()));
        }
        WM_RBUTTONUP => {
            push(PlatformEvent::Pointer(InputEvent::SecondaryDown));
            if let Some(menu) = MENUS.with(|menus| menus.borrow().pet) {
                show_menu(menu);
            }
        }
        TRAY_MESSAGE => match lparam as u32 {
            WM_LBUTTONUP => push(PlatformEvent::MenuAction(MenuAction::SummonPet)),
            WM_RBUTTONUP => {
                if let Some(menu) = MENUS.with(|menus| menus.borrow().tray) {
                    show_menu(menu);
                }
            }
            _ => {}
        },
        WM_APP => {}
        WM_CAPTURECHANGED => {
            if take_capture() {
                push(PlatformEvent::InputLost);
            }
        }
        WM_HOTKEY => match wparam as i32 {
            SUMMON_ID => push(PlatformEvent::Hotkey(HotkeyId::Summon)),
            HIDE_ID => push(PlatformEvent::Hotkey(HotkeyId::Hide)),
            _ => {}
        },
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => signal(|signals| {
            signals.screens_changed = true;
            signals.environment_changed = true;
        }),
        WM_POWERBROADCAST => {
            signal(|signals| signals.environment_changed = true);
            if wparam == PBT_APMRESUMEAUTOMATIC as WPARAM {
                signal(|signals| signals.front_changed = true);
                push(PlatformEvent::SleepResumed);
            }
            return 1;
        }
        WM_CLOSE => return 0,
        WM_ENDSESSION => {
            if wparam != 0 {
                push(PlatformEvent::QuitRequested);
            }
        }
        _ if is_taskbar_restart(window, message) => {
            add_tray_icon(window);
        }
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    0
}

unsafe extern "system" fn front_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    signal(|signals| signals.front_changed = true);
}

unsafe extern "system" fn location_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if object == OBJID_WINDOW && child == 0 {
        signal(|signals| {
            signals.watched_moved |= signals.watched_window == window as usize;
        });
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

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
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

fn top_level_windows() -> Vec<HWND> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(collect_window), &mut windows as *mut _ as LPARAM);
    }
    windows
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

fn monitors() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            &mut handles as *mut _ as LPARAM,
        );
    }
    handles.into_iter().filter_map(monitor_info).collect()
}

fn taskbar_rects() -> Vec<Rect> {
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
        for window in top_level_windows() {
            if IsWindowVisible(window) == 0 {
                continue;
            }
            let mut buffer = [0u16; 64];
            GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32);
            let name = wide_text(&buffer);
            if matches!(name.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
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

#[derive(Default)]
struct Layout {
    physical: Vec<PhysicalDisplay>,
    logical: Vec<Rect>,
    displays: Vec<DisplayInfo>,
}

impl Layout {
    fn query() -> Option<Self> {
        let monitors = monitors();
        if monitors.is_empty() {
            return None;
        }
        let physical: Vec<PhysicalDisplay> = monitors
            .iter()
            .map(|m| PhysicalDisplay {
                frame: m.frame,
                scale_factor: m.scale,
                is_primary: m.is_primary,
            })
            .collect();
        let logical = logical_frames(&physical);
        let mut layout = Self {
            physical,
            logical,
            displays: Vec::new(),
        };
        let bars = taskbar_rects();
        layout.displays = monitors
            .into_iter()
            .zip(&layout.logical)
            .map(|(monitor, &frame)| {
                let dock = dock_rect_from(&monitor.frame, &monitor.work_area, &bars);
                DisplayInfo {
                    display_id: monitor.display_id,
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
        Some(layout)
    }

    fn convert(&self, rect: Rect) -> Rect {
        physical_to_logical(&rect, &self.physical, &self.logical)
    }

    fn point(&self, physical: Point) -> Point {
        let logical = self.convert(Rect::new(physical.x, physical.y, 1.0, 1.0));
        Point::new(logical.x, logical.y)
    }

    fn scale_of(&self, display_id: &str) -> f32 {
        self.displays
            .iter()
            .find(|d| d.display_id == display_id)
            .or_else(|| self.displays.iter().find(|d| d.is_primary))
            .map_or(1.0, |d| d.scale_factor)
    }

    fn pixels(&self, rect: Rect, anchor: Point, scale: f32) -> PixelRect {
        self.aligned_pixels(rect, anchor, scale).0
    }

    fn aligned_pixels(&self, rect: Rect, anchor: Point, scale: f32) -> (PixelRect, [f32; 2]) {
        let base = logical_to_physical(anchor, &self.physical, &self.logical);
        let origin = Point::new(
            base.x + (rect.x - anchor.x) * scale,
            base.y + (rect.y - anchor.y) * scale,
        );
        let (point, offset) = snap_picture(origin, 1.0);
        (
            PixelRect {
                x: point.x as i32,
                y: point.y as i32,
                width: raster_side(rect.width, scale) as i32,
                height: raster_side(rect.height, scale) as i32,
            },
            offset,
        )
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

fn physical_bounds(window: HWND) -> Option<Rect> {
    unsafe {
        let mut rect: RECT = zeroed();
        (dwm_attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect)
            || GetWindowRect(window, &mut rect) != 0)
            .then(|| to_rect(rect))
    }
}

fn on_screen_bounds(window: HWND, layout: &Layout) -> Option<Rect> {
    let on_screen = unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 };
    if !on_screen || cloak_state(window) != 0 {
        return None;
    }
    Some(layout.convert(physical_bounds(window)?))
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

fn is_shell_window(window: HWND) -> bool {
    let mut buffer = [0u16; 256];
    unsafe {
        GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32);
    }
    SHELL_CLASSES.contains(&wide_text(&buffer).as_str())
}

fn owner_pid(window: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (pid, thread)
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

fn snapshot_window(window: HWND, z_order: usize, layout: &Layout) -> WindowSnapshot {
    let (pid, _) = owner_pid(window);
    let (visible, ex_style, owner) = unsafe {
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
    let shell = is_shell_window(window);
    let click_through = WS_EX_TRANSPARENT | WS_EX_LAYERED;
    let is_click_through = ex_style & click_through == click_through;
    let covers_screen = layout
        .displays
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
            || covers_work_area(&bounds, &layout.displays, MAXIMIZED_TOLERANCE),
        is_transparent: alpha < MIN_VISIBLE_ALPHA,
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

#[derive(Clone, Copy, PartialEq)]
struct PixelRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

struct Panel {
    window: HWND,
    rect: Option<PixelRect>,
    shown: bool,
}

impl Panel {
    fn new(class: &[u16], extra_style: u32) -> Result<Self, String> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | extra_style,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if window.is_null() {
            return Err("cannot create the pet window".to_string());
        }
        Ok(Self {
            window,
            rect: None,
            shown: false,
        })
    }

    fn place(&mut self, rect: PixelRect) {
        if self.rect == Some(rect) {
            return;
        }
        self.rect = Some(rect);
        unsafe {
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | if self.shown { SWP_NOZORDER } else { 0 },
            );
        }
    }

    fn refresh(&mut self) {
        self.rect = None;
        self.shown = unsafe { IsWindowVisible(self.window) != 0 };
    }

    fn show(&mut self) {
        if !std::mem::replace(&mut self.shown, true) {
            unsafe {
                ShowWindow(self.window, SW_SHOWNOACTIVATE);
            }
        }
    }

    fn hide(&mut self) {
        if std::mem::replace(&mut self.shown, false) {
            unsafe {
                ShowWindow(self.window, SW_HIDE);
            }
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

struct HintWindow {
    panel: Panel,
    scale: f32,
    font: windows_sys::Win32::Graphics::Gdi::HFONT,
    text: &'static str,
}

impl HintWindow {
    fn new(scale: f32, affinity: u32) -> Option<Self> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETFONT};
        const CENTER: u32 = 1;
        const CENTER_IMAGE: u32 = 0x200;
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP | CENTER | CENTER_IMAGE,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if window.is_null() {
            return None;
        }
        let panel = Panel {
            window,
            rect: None,
            shown: false,
        };
        let font = unsafe {
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
            if affinity != WDA_NONE && SetWindowDisplayAffinity(window, affinity) == 0 {
                return None;
            }
            let font = preferences::system_font((scale * BASE_DPI).round() as u32);
            SendMessageW(window, WM_SETFONT, font as usize, 0);
            font
        };
        Some(Self {
            panel,
            scale,
            font,
            text: "",
        })
    }

    fn show(&mut self, rect: PixelRect, text: &'static str) {
        if self.text != text {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                    self.panel.window,
                    wide(text).as_ptr(),
                );
            }
            self.text = text;
        }
        self.panel.place(rect);
        self.panel.show();
    }
}

impl Drop for HintWindow {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETFONT};
        unsafe {
            SendMessageW(self.panel.window, WM_SETFONT, 0, 0);
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

struct Tray {
    window: HWND,
    added: bool,
}

impl Tray {
    fn new(class: &[u16]) -> Result<Self, String> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if window.is_null() {
            return Err("cannot create the tray window".to_string());
        }
        let restarted = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        signal(|signals| {
            signals.tray_owner = window as usize;
            signals.taskbar_created = restarted;
        });
        Ok(Self {
            window,
            added: false,
        })
    }

    fn add(&mut self) {
        if !self.added {
            self.added = add_tray_icon(self.window);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        signal(|signals| signals.tray_owner = 0);
        unsafe {
            if self.added {
                Shell_NotifyIconW(NIM_DELETE, &tray_data(self.window));
            }
            DestroyWindow(self.window);
        }
    }
}

struct Surface {
    context: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    side: u32,
}

impl Surface {
    fn new(side: u32) -> Option<Self> {
        unsafe {
            let context = CreateCompatibleDC(null_mut());
            if context.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = side as i32;
            info.bmiHeader.biHeight = -(side as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(context);
                return None;
            }
            Some(Self {
                context,
                bitmap,
                previous: SelectObject(context, bitmap),
                bits: bits.cast(),
                side,
            })
        }
    }

    fn present_rgba(&mut self, window: HWND, buffer: pet_render::RgbaBuffer) -> bool {
        let bytes = convert_pixels(buffer.data, true);
        let size = SIZE {
            cx: self.side as i32,
            cy: self.side as i32,
        };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: u8::MAX,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let capacity = self.side as usize * self.side as usize * 4;
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.bits, bytes.len().min(capacity));
            UpdateLayeredWindow(
                window,
                null_mut(),
                null(),
                &size,
                self.context,
                &origin,
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.context, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

struct Watched {
    id: u64,
    hook: HWINEVENTHOOK,
    bounds: Rect,
    sampled: Instant,
}

impl Drop for Watched {
    fn drop(&mut self) {
        signal(|signals| {
            signals.watched_window = 0;
            signals.watched_moved = false;
        });
        if !self.hook.is_null() {
            unsafe {
                UnhookWinEvent(self.hook);
            }
        }
    }
}

struct Picture {
    picture: Panel,
    gate: RenderGate,
    surface: Option<Surface>,
}
impl Picture {
    fn new() -> Result<Self, String> {
        let picture = Panel::new(&wide("Desk2petWindow"), WS_EX_TRANSPARENT)?;
        Ok(Self {
            picture,
            surface: None,
            gate: RenderGate::default(),
        })
    }
    fn draw(&mut self, frame: &PetVisualFrame, side: u32, offset: [f32; 2]) -> bool {
        self.draw_rgba(rasterize_frame_at(frame, side, side, offset), side)
    }

    fn draw_rgba(&mut self, rgba: pet_render::RgbaBuffer, side: u32) -> bool {
        if self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.side != side)
        {
            self.surface = Surface::new(side);
        }
        let window = self.picture.window;
        self.surface
            .as_mut()
            .is_some_and(|surface| surface.present_rgba(window, rgba))
    }
}

pub struct WindowsBackend {
    pictures: Vec<Picture>,
    toy_picture: Option<Picture>,
    input: Panel,
    tray: Tray,
    front_hook: HWINEVENTHOOK,
    layout: Layout,
    announced: Vec<DisplayInfo>,
    hotkeys: Vec<i32>,
    clock: Instant,
    environment: Option<(Instant, PlatformEnvironment)>,
    notification: Option<i32>,
    notification_checked: Option<Instant>,
    active_window: Option<Rect>,
    active_checked: Option<Instant>,
    watched: Option<Watched>,
    poll_hz: u16,
    frames: u64,
    hint: Option<HintWindow>,
    affinity: u32,
    preferences: preferences::Preferences,
    settings_requests: u64,
    sprite_pack: Option<std::sync::Arc<pet_render::SpritePack>>,
    sound_cache: HashMap<pet_core::SoundCue, Vec<u8>>,
}

impl WindowsBackend {
    pub fn new() -> Result<Self, String> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let layout = Layout::query().ok_or_else(|| "no displays found".to_string())?;
        let class_name = wide("Desk2petWindow");
        unsafe {
            let mut class: WNDCLASSEXW = zeroed();
            class.cbSize = size_of::<WNDCLASSEXW>() as u32;
            class.lpfnWndProc = Some(window_proc);
            class.hInstance = GetModuleHandleW(null());
            class.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            class.hbrBackground = GetStockObject(BLACK_BRUSH);
            class.lpszClassName = class_name.as_ptr();
            RegisterClassExW(&class);
        }
        let picture = Picture::new()?;
        let input = Panel::new(&class_name, 0)?;
        let tray = Tray::new(&class_name)?;
        let front_hook = unsafe {
            SetLayeredWindowAttributes(input.window, 0, INPUT_ALPHA, LWA_ALPHA);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(front_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        Ok(Self {
            pictures: vec![picture],
            toy_picture: None,
            input,
            tray,
            front_hook,
            announced: layout.displays.clone(),
            layout,

            hotkeys: Vec::new(),
            clock: Instant::now(),
            environment: None,
            notification: None,
            notification_checked: None,
            active_window: None,
            active_checked: None,
            watched: None,
            poll_hz: 0,
            frames: 0,
            hint: None,
            affinity: WDA_NONE,
            preferences: preferences::Preferences::default(),
            settings_requests: 0,
            sprite_pack: None,
            sound_cache: HashMap::new(),
        })
    }

    fn unregister_hotkeys(&mut self) {
        for id in self.hotkeys.drain(..) {
            unsafe {
                UnregisterHotKey(self.pictures[0].picture.window, id);
            }
        }
    }

    fn register_hotkey(&mut self, text: &str, id: i32) -> bool {
        let Some(shortcut) = parse_shortcut(text) else {
            return false;
        };
        let registered = unsafe {
            RegisterHotKey(
                self.pictures[0].picture.window,
                id,
                shortcut.windows_modifiers() | MOD_NOREPEAT,
                shortcut.windows_key_code(),
            )
        } != 0;
        if registered {
            self.hotkeys.push(id);
        }
        registered
    }

    fn check_notification_state(&mut self, events: &mut Vec<PlatformEvent>) {
        self.notification_checked = Some(Instant::now());
        let mut state = 0;
        if unsafe { SHQueryUserNotificationState(&mut state) } < 0 {
            return;
        }
        if self.notification.replace(state) != Some(state) {
            events.push(PlatformEvent::Fullscreen(FullscreenSignal::Windows(
                WindowsFullscreenSignal::NotificationState(state),
            )));
        }
    }

    fn check_active_window(&mut self, events: &mut Vec<PlatformEvent>) {
        self.active_checked = Some(Instant::now());
        let window = unsafe { GetForegroundWindow() };
        let active = (!window.is_null()
            && owner_pid(window).0 != std::process::id()
            && !is_shell_window(window))
        .then(|| on_screen_bounds(window, &self.layout))
        .flatten();
        if active != self.active_window {
            self.active_window = active;
            events.push(PlatformEvent::ActiveWindow(active));
        }
    }

    fn report_watched(&mut self, events: &mut Vec<PlatformEvent>) {
        if !SIGNALS.with(|signals| signals.borrow().watched_moved) {
            return;
        }
        let Some(watched) = self.watched.as_mut() else {
            return;
        };
        let elapsed = watched.sampled.elapsed();
        if elapsed < MOVE_SAMPLE_MIN {
            return;
        }
        signal(|signals| signals.watched_moved = false);
        let window = watched.id as usize as HWND;
        let Some(bounds) = on_screen_bounds(window, &self.layout) else {
            return;
        };
        let previous = std::mem::replace(&mut watched.bounds, bounds);
        watched.sampled = Instant::now();
        if bounds == previous {
            return;
        }
        let event = if bounds.width != previous.width || bounds.height != previous.height {
            TrackedWindowEvent::Resized(bounds)
        } else {
            let (dx, dy) = (bounds.x - previous.x, bounds.y - previous.y);
            TrackedWindowEvent::Moved {
                dx,
                dy,
                speed_px_s: dx.hypot(dy) / elapsed.min(MOVE_SAMPLE_MAX).as_secs_f32(),
            }
        };
        events.push(PlatformEvent::Window(event));
    }
}

impl Drop for WindowsBackend {
    fn drop(&mut self) {
        unsafe {
            PlaySoundW(null(), null_mut(), 0);
        }
        self.watched = None;
        self.unregister_hotkeys();
        MENUS
            .with(|menus| std::mem::take(&mut *menus.borrow_mut()))
            .destroy();
        if !self.front_hook.is_null() {
            unsafe {
                UnhookWinEvent(self.front_hook);
            }
        }
    }
}

impl PlatformBackend for WindowsBackend {
    fn platform(&self) -> PlatformConvention {
        PlatformConvention::Windows
    }

    fn supports_capture_exclusion(&self) -> bool {
        true
    }

    fn query_displays(&mut self) -> Vec<DisplayInfo> {
        if let Some(layout) = Layout::query() {
            self.layout = layout;
        }
        self.layout.displays.clone()
    }

    fn query_windows(&mut self) -> Vec<WindowSnapshot> {
        let handles = top_level_windows();
        let mut snapshots: Vec<WindowSnapshot> = handles
            .iter()
            .enumerate()
            .map(|(z_order, &window)| snapshot_window(window, z_order, &self.layout))
            .collect();
        let mut inspected = 0;
        let mut extra = Vec::new();
        for (&hwnd, snap) in handles.iter().zip(snapshots.iter()) {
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
                for (idx, bounds) in child_boxes(hwnd, snap.bounds, &self.layout)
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
        snapshots.extend(extra);
        snapshots
    }

    fn query_single_window(&mut self, window_id: u64) -> Option<Rect> {
        let bounds = on_screen_bounds(window_id as usize as HWND, &self.layout)?;
        if let Some(watched) = self.watched.as_mut().filter(|w| w.id == window_id) {
            watched.bounds = bounds;
            watched.sampled = Instant::now();
        }
        Some(bounds)
    }

    fn query_cursor_and_modifiers(&mut self) -> CursorSample {
        unsafe {
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            let mut last = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            let idle = if GetLastInputInfo(&mut last) != 0 {
                GetTickCount().wrapping_sub(last.dwTime)
            } else {
                0
            };
            CursorSample {
                pos: self
                    .layout
                    .point(Point::new(point.x as f32, point.y as f32)),
                primary_down: GetAsyncKeyState(i32::from(primary)) < 0,
                shift_down: GetAsyncKeyState(i32::from(VK_SHIFT)) < 0,
                last_system_input_ms: (INPUT_CLOCK_BASE_MS
                    + self.clock.elapsed().as_millis() as u64)
                    .saturating_sub(u64::from(idle)),
            }
        }
    }

    fn register_hotkeys(
        &mut self,
        summon: Option<&str>,
        hide: Option<&str>,
    ) -> HotkeyRegistrationResult {
        self.unregister_hotkeys();
        let mut conflicts =
            |text: Option<&str>, id| text.is_some_and(|text| !self.register_hotkey(text, id));
        HotkeyRegistrationResult {
            summon_conflict: conflicts(summon, SUMMON_ID),
            hide_conflict: conflicts(hide, HIDE_ID),
        }
    }

    fn resize_group(&mut self, count: usize) -> bool {
        self.pictures.truncate(count);
        while self.pictures.len() < count {
            let Ok(picture) = Picture::new() else {
                return false;
            };
            unsafe {
                SetWindowDisplayAffinity(picture.picture.window, self.affinity);
            }
            self.pictures.push(picture);
        }
        true
    }
    fn apply_frame(&mut self, output: &StepOutput, frame: Option<&PetVisualFrame>) {
        self.apply_slot(0, true, output, frame);
    }
    fn apply_slot(
        &mut self,
        index: usize,
        focus: bool,
        output: &StepOutput,
        frame: Option<&PetVisualFrame>,
    ) {
        if focus {
            self.poll_hz = output.cursor_poll_hz;
        }
        let picture = &mut self.pictures[index];
        if focus && !output.input_window_enabled && take_capture() {
            unsafe {
                ReleaseCapture();
            }
        }
        let Some(frame) = frame.filter(|_| output.visible) else {
            if focus {
                self.input.hide();
            }
            picture.picture.hide();
            picture.gate.reset();
            return;
        };
        let scale = self.layout.scale_of(&output.display_id);
        let side = raster_side(frame.size_px, scale);
        let (rect, residual) = self.layout.aligned_pixels(
            picture_rect(output.position, frame.size_px),
            output.position,
            scale,
        );
        let subpixel = output.action.is_stride_locked()
            || output.hold.is_some()
            || output.action.is_movement()
            || output.blend.is_some();
        let offset = if subpixel { residual } else { [0.0; 2] };
        if picture.gate.admit_at(output, frame, side, offset) {
            let drawn = if index == 0 {
                if let Some(pack) = &self.sprite_pack {
                    picture.draw_rgba(pack.rasterize(output, side, offset), side)
                } else {
                    picture.draw(frame, side, offset)
                }
            } else {
                picture.draw(frame, side, offset)
            };
            if drawn {
                self.frames += 1;
            } else {
                picture.gate.reset();
            }
        }
        picture.picture.place(rect);
        picture.picture.show();
        if !focus {
            return;
        }
        if output.input_window_enabled {
            let hit = if index == 0 {
                self.sprite_pack
                    .as_ref()
                    .and_then(|p| p.frame_for(output))
                    .map_or_else(
                        || hit_rect(output.position, frame.size_px),
                        |f| sprite_hit_rect(output.position, frame.size_px, f.opaque_bounds),
                    )
            } else {
                hit_rect(output.position, frame.size_px)
            };
            self.input
                .place(self.layout.pixels(hit, output.position, scale));
            self.input.show();
        } else {
            self.input.hide();
        }
    }

    fn set_capture_exclusion(&mut self, enabled: bool) {
        let affinity = if enabled {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe {
            self.affinity = affinity;
            for picture in &self.pictures {
                SetWindowDisplayAffinity(picture.picture.window, affinity);
            }
            if let Some(toy) = &self.toy_picture {
                SetWindowDisplayAffinity(toy.picture.window, affinity);
            }
            SetWindowDisplayAffinity(self.input.window, affinity);
            self.hint = None;
        }
    }

    fn show_hint(&mut self, hint: Option<crate::guide::Hint>) {
        let Some(hint) = hint else {
            self.hint = None;
            return;
        };
        let center = hint.rect.center();
        let scale = self
            .layout
            .displays
            .iter()
            .find(|display| display.frame.contains(center))
            .map_or(1.0, |display| display.scale_factor);
        let rect = self.layout.pixels(hint.rect, center, scale);
        if self
            .hint
            .as_ref()
            .is_none_or(|window| window.scale != scale)
        {
            self.hint = HintWindow::new(scale, self.affinity);
        }
        if let Some(window) = &mut self.hint {
            window.show(rect, hint.text);
        }
    }

    fn invalidate_surface(&mut self) {
        for picture in &mut self.pictures {
            picture.gate.reset();
            picture.picture.refresh();
        }
        self.input.refresh();
        if let Some(hint) = &mut self.hint {
            hint.panel.refresh();
        }
        for picture in &mut self.pictures {
            picture.surface = None;
        }
    }

    fn open_settings_window(&mut self) {
        self.preferences.requested = true;
    }

    fn settings_active(&self) -> bool {
        self.preferences.active()
    }

    fn sync_settings(&mut self, form: crate::settings::SettingsForm) {
        if self.preferences.sync(form) {
            self.settings_requests += 1;
        }
    }

    fn drain_platform_events(&mut self) -> Vec<PlatformEvent> {
        self.preferences.collect_closed();
        let (mut events, screens_changed, front_changed, environment_changed) =
            SIGNALS.with(|signals| {
                let mut signals = signals.borrow_mut();
                (
                    std::mem::take(&mut signals.events),
                    std::mem::take(&mut signals.screens_changed),
                    std::mem::take(&mut signals.front_changed),
                    std::mem::take(&mut signals.environment_changed),
                )
            });
        for event in &mut events {
            if let PlatformEvent::PointerDown(at)
            | PlatformEvent::PointerMove(at)
            | PlatformEvent::PointerUp(at) = event
            {
                *at = self.layout.point(*at);
            }
        }
        if environment_changed {
            self.environment = None;
        }
        if screens_changed {
            let displays = self.query_displays();
            if displays != self.announced {
                self.announced = displays;
                events.push(PlatformEvent::DisplaysChanged);
            }
        }
        let due = |checked: Option<Instant>, interval| {
            front_changed || checked.is_none_or(|at| at.elapsed() >= interval)
        };
        if due(self.notification_checked, NOTIFICATION_INTERVAL) {
            self.check_notification_state(&mut events);
        }
        if due(self.active_checked, ACTIVE_WINDOW_INTERVAL) {
            self.check_active_window(&mut events);
        }
        self.report_watched(&mut events);
        events
    }

    fn query_environment(&mut self) -> PlatformEnvironment {
        if let Some((at, environment)) = self.environment {
            if at.elapsed() < ENVIRONMENT_TTL {
                return environment;
            }
        }
        let environment = unsafe {
            let mut power: SYSTEM_POWER_STATUS = zeroed();
            let mut animations: i32 = 1;
            let read = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animations as *mut i32).cast(),
                0,
            ) != 0;
            let has_power = GetSystemPowerStatus(&mut power) != 0;
            PlatformEnvironment {
                on_battery: has_power && power.ACLineStatus == 0,
                power_saver: has_power && power.SystemStatusFlag != 0,
                reduced_motion: read && animations == 0,
            }
        };
        self.environment = Some((Instant::now(), environment));
        environment
    }

    fn watch_window(&mut self, window_id: Option<u64>) {
        if self.watched.as_ref().map(|watched| watched.id) == window_id {
            return;
        }
        self.watched = None;
        let Some(id) = window_id else {
            return;
        };
        let window = id as usize as HWND;
        let Some(bounds) = on_screen_bounds(window, &self.layout) else {
            return;
        };
        let (pid, thread) = owner_pid(window);
        signal(|signals| signals.watched_window = window as usize);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                null_mut(),
                Some(location_changed),
                pid,
                thread,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        self.watched = Some(Watched {
            id,
            hook,
            bounds,
            sampled: Instant::now(),
        });
    }

    fn sync_menus(&mut self, tray: &[MenuItem], pet_context: &[MenuItem]) {
        let mut commands = MenuCommands::default();
        let tray = build_menu(&mut NativeMenus, tray, &mut commands);
        let pet = build_menu(&mut NativeMenus, pet_context, &mut commands);
        MENUS
            .with(|menus| {
                std::mem::replace(
                    &mut *menus.borrow_mut(),
                    Menus {
                        tray: Some(tray),
                        pet: Some(pet),
                        commands,
                    },
                )
            })
            .destroy();
        self.tray.add();
    }

    fn play_sound(&mut self, cue: pet_core::SoundCue) {
        let wav = self
            .sound_cache
            .entry(cue)
            .or_insert_with(|| pet_render::synthesize_wav(cue));
        unsafe {
            PlaySoundW(
                wav.as_ptr().cast(),
                null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }

    fn apply_toy(&mut self, toy: Option<&pet_core::ToyState>) {
        let Some(toy) = toy else {
            if let Some(picture) = self.toy_picture.as_mut() {
                picture.picture.hide();
                picture.gate.reset();
            }
            return;
        };
        if self.toy_picture.is_none() {
            let Ok(picture) = Picture::new() else {
                return;
            };
            unsafe {
                SetWindowDisplayAffinity(picture.picture.window, self.affinity);
            }
            self.toy_picture = Some(picture);
        }
        let scale = self
            .layout
            .displays
            .iter()
            .find(|d| d.frame.contains(toy.position))
            .or_else(|| self.layout.displays.iter().find(|d| d.is_primary))
            .map_or(1.0, |d| d.scale_factor);
        let frame = pet_render::build_toy_frame(toy);
        let side = raster_side(frame.size_px, scale);
        let (rect, residual) = self
            .layout
            .aligned_pixels(toy.bounds(), toy.position, scale);
        if let Some(picture) = self.toy_picture.as_mut() {
            if picture.draw(&frame, side, residual) {
                self.frames += 1;
            }
            picture.picture.place(rect);
            picture.picture.show();
        }
    }

    fn set_sprite_pack(&mut self, pack: Option<std::sync::Arc<pet_render::SpritePack>>) {
        self.sprite_pack = pack;
        if let Some(first) = self.pictures.first_mut() {
            first.gate.reset();
        }
    }

    fn pick_sprite_pack_folder(&mut self) -> Option<String> {
        let title = wide("desk2pet");
        let mut display = [0u16; 260];
        let mut info: BROWSEINFOW = unsafe { zeroed() };
        info.hwndOwner = self.tray.window;
        info.pszDisplayName = display.as_mut_ptr();
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS;
        unsafe {
            let pidl = SHBrowseForFolderW(&info);
            if pidl.is_null() {
                return None;
            }
            let mut path = [0u16; 1024];
            let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0;
            CoTaskMemFree(pidl.cast());
            ok.then(|| wide_text(&path)).filter(|p| !p.is_empty())
        }
    }

    fn query_launch_at_login(&self) -> crate::launch_login::LaunchAtLoginState {
        crate::launch_login::query_system_state()
    }

    fn set_launch_at_login(&mut self, enabled: bool) -> Result<bool, String> {
        crate::launch_login::set_system_state(enabled)
    }
}

impl NativeShell for WindowsBackend {
    const NAME: &'static str = "windows";

    fn waker(&self) -> Box<dyn Fn() + Send> {
        let window = self.pictures[0].picture.window as usize;
        Box::new(move || unsafe {
            PostMessageW(window as HWND, WM_APP, 0, 0);
        })
    }

    fn wait(&mut self, timeout: Option<Duration>) {
        let millis = timeout.map_or(INFINITE, |timeout| {
            timeout
                .as_micros()
                .div_ceil(1_000)
                .min(u128::from(INFINITE - 1)) as u32
        });
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), millis, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut message: MSG = zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    push(PlatformEvent::QuitRequested);
                }
                if self.preferences.route(&message) {
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    fn utc_offset_minutes(&self) -> i32 {
        unsafe {
            let mut zone: TIME_ZONE_INFORMATION = zeroed();
            let seasonal = match GetTimeZoneInformation(&mut zone) {
                TIME_ZONE_ID_DAYLIGHT => zone.DaylightBias,
                _ => zone.StandardBias,
            };
            -(zone.Bias + seasonal)
        }
    }

    fn cursor_poll_hz(&self) -> u16 {
        self.poll_hz
    }

    fn max_refresh_hz(&self) -> f32 {
        self.layout
            .displays
            .iter()
            .map(|d| d.refresh_hz)
            .fold(60.0_f32, f32::max)
    }

    fn next_check_in(&self) -> Option<Duration> {
        let until = |checked: Option<Instant>, interval: Duration| {
            checked.map_or(Duration::ZERO, |at| interval.saturating_sub(at.elapsed()))
        };
        let notification = until(self.notification_checked, NOTIFICATION_INTERVAL);
        let moved = SIGNALS.with(|signals| signals.borrow().watched_moved);
        let pending = self
            .watched
            .as_ref()
            .filter(|_| moved)
            .map(|watched| until(Some(watched.sampled), MOVE_SAMPLE_MIN));
        Some(pending.map_or(notification, |pending| pending.min(notification)))
    }

    fn visible_pictures(&self) -> usize {
        self.pictures.iter().filter(|p| p.picture.shown).count()
    }

    fn frames_rendered(&self) -> u64 {
        self.frames
    }

    fn set_size_slider(&self, px: u32) -> bool {
        self.preferences.set_size_slider(px)
    }

    fn activate_pet_button(&self, index: usize) -> bool {
        self.preferences.activate_pet_button(index)
    }

    fn settings_requests(&self) -> u64 {
        self.settings_requests
    }

    fn menu_entries(&self) -> u64 {
        MENUS.with(|menus| {
            let menus = menus.borrow();
            [menus.tray, menus.pet]
                .into_iter()
                .flatten()
                .map(|menu| unsafe { GetMenuItemCount(menu) }.max(0) as u64)
                .sum()
        })
    }
}

mod preferences;
