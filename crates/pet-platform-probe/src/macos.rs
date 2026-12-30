use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};

use pet_core::{covers_work_area, dock_rect_from, DisplayInfo, Rect, WindowSnapshot};

use crate::report::Capture;

type CfRef = *const c_void;
type Id = *mut c_void;
type Sel = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CgPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CgSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CgRect {
    origin: CgPoint,
    size: CgSize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EdgeInsets {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

const UTF8: u32 = 0x0800_0100;
const CF_NUMBER_SINT64: isize = 4;
const CF_NUMBER_FLOAT64: isize = 6;
const LIST_ON_SCREEN_ONLY: u32 = 1;
const LIST_INCLUDING_WINDOW: u32 = 8;
const LIST_EXCLUDE_DESKTOP: u32 = 16;
const DOCK_LAYER: i64 = 20;
const MENU_BAR_LAYER: i64 = 24;
const ACTIVATION_POLICY_REGULAR: isize = 0;
const MAXIMIZED_TOLERANCE: f32 = 8.0;
const HELPER_OWNERS: [&str; 8] = [
    "Window Server",
    "SystemUIServer",
    "Control Center",
    "Notification Center",
    "Spotlight",
    "Dock",
    "UniversalControl",
    "UserNotificationCenter",
];

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(value: CfRef);
    fn CFArrayGetCount(array: CfRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
    fn CFDictionaryGetValue(dictionary: CfRef, key: CfRef) -> CfRef;
    fn CFBooleanGetValue(boolean: CfRef) -> u8;
    fn CFNumberGetValue(number: CfRef, kind: isize, out: *mut c_void) -> u8;
    fn CFStringGetCString(string: CfRef, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFStringCreateWithCString(allocator: CfRef, text: *const c_char, encoding: u32) -> CfRef;
    fn CFUUIDCreateString(allocator: CfRef, uuid: CfRef) -> CfRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGWindowNumber: CfRef;
    static kCGWindowOwnerName: CfRef;
    static kCGWindowOwnerPID: CfRef;
    static kCGWindowLayer: CfRef;
    static kCGWindowAlpha: CfRef;
    static kCGWindowBounds: CfRef;
    static kCGWindowIsOnscreen: CfRef;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CfRef;
    fn CGRectMakeWithDictionaryRepresentation(dictionary: CfRef, rect: *mut CgRect) -> bool;
    fn CGDisplayBounds(display: u32) -> CgRect;
    fn CGMainDisplayID() -> u32;
}

#[link(name = "ColorSync", kind = "framework")]
extern "C" {
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> CfRef;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

struct Owned(CfRef);

impl Owned {
    fn new(value: CfRef) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

struct Pool(*mut c_void);

impl Pool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

unsafe fn class(name: &CStr) -> Id {
    objc_getClass(name.as_ptr())
}

unsafe fn send<R>(receiver: Id, selector: &CStr) -> R {
    let function: unsafe extern "C" fn(Id, Sel) -> R =
        std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    function(receiver, sel_registerName(selector.as_ptr()))
}

unsafe fn send_with<A, R>(receiver: Id, selector: &CStr, argument: A) -> R {
    let function: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    function(receiver, sel_registerName(selector.as_ptr()), argument)
}

#[cfg(target_arch = "aarch64")]
unsafe fn send_struct<R>(receiver: Id, selector: &CStr) -> R {
    send(receiver, selector)
}

#[cfg(target_arch = "x86_64")]
unsafe fn send_struct<R>(receiver: Id, selector: &CStr) -> R {
    let function: unsafe extern "C" fn(*mut R, Id, Sel) =
        std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
    let mut out = std::mem::MaybeUninit::<R>::uninit();
    function(
        out.as_mut_ptr(),
        receiver,
        sel_registerName(selector.as_ptr()),
    );
    out.assume_init()
}

unsafe fn text(string: CfRef) -> String {
    let mut buffer = [0 as c_char; 512];
    if string.is_null()
        || CFStringGetCString(string, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) == 0
    {
        return String::new();
    }
    CStr::from_ptr(buffer.as_ptr())
        .to_string_lossy()
        .into_owned()
}

unsafe fn integer(dictionary: CfRef, key: CfRef) -> Option<i64> {
    let number = CFDictionaryGetValue(dictionary, key);
    let mut out = 0i64;
    let read = !number.is_null()
        && CFNumberGetValue(number, CF_NUMBER_SINT64, (&mut out as *mut i64).cast()) != 0;
    read.then_some(out)
}

unsafe fn float(dictionary: CfRef, key: CfRef) -> Option<f64> {
    let number = CFDictionaryGetValue(dictionary, key);
    let mut out = 0f64;
    let read = !number.is_null()
        && CFNumberGetValue(number, CF_NUMBER_FLOAT64, (&mut out as *mut f64).cast()) != 0;
    read.then_some(out)
}

fn to_rect(rect: CgRect) -> Rect {
    Rect::new(
        rect.origin.x as f32,
        rect.origin.y as f32,
        rect.size.width as f32,
        rect.size.height as f32,
    )
}

unsafe fn bounds_of(dictionary: CfRef) -> Option<Rect> {
    let value = CFDictionaryGetValue(dictionary, kCGWindowBounds);
    let mut rect = CgRect::default();
    let read = !value.is_null() && CGRectMakeWithDictionaryRepresentation(value, &mut rect);
    read.then(|| to_rect(rect))
}

struct RawWindow {
    id: u64,
    owner_name: String,
    pid: i64,
    layer: i64,
    alpha: f32,
    bounds: Rect,
}

fn raw_windows() -> Result<Vec<RawWindow>, String> {
    unsafe {
        let list = Owned::new(CGWindowListCopyWindowInfo(
            LIST_ON_SCREEN_ONLY | LIST_EXCLUDE_DESKTOP,
            0,
        ))
        .ok_or("window list unavailable: no window server session")?;
        Ok((0..CFArrayGetCount(list.0))
            .filter_map(|index| {
                let entry = CFArrayGetValueAtIndex(list.0, index);
                Some(RawWindow {
                    id: integer(entry, kCGWindowNumber)? as u64,
                    owner_name: text(CFDictionaryGetValue(entry, kCGWindowOwnerName)),
                    pid: integer(entry, kCGWindowOwnerPID)?,
                    layer: integer(entry, kCGWindowLayer)?,
                    alpha: float(entry, kCGWindowAlpha)? as f32,
                    bounds: bounds_of(entry)?,
                })
            })
            .collect())
    }
}

pub fn window_bounds(id: u64) -> Option<Rect> {
    let id = u32::try_from(id).ok()?;
    unsafe {
        let list = Owned::new(CGWindowListCopyWindowInfo(LIST_INCLUDING_WINDOW, id))?;
        (0..CFArrayGetCount(list.0))
            .map(|index| CFArrayGetValueAtIndex(list.0, index))
            .find(|&entry| integer(entry, kCGWindowNumber) == Some(i64::from(id)))
            .filter(|&entry| {
                let on_screen = CFDictionaryGetValue(entry, kCGWindowIsOnscreen);
                !on_screen.is_null() && CFBooleanGetValue(on_screen) != 0
            })
            .and_then(|entry| bounds_of(entry))
    }
}

unsafe fn display_uuid(display: u32) -> String {
    Owned::new(CGDisplayCreateUUIDFromDisplayID(display))
        .and_then(|uuid| Owned::new(CFUUIDCreateString(std::ptr::null(), uuid.0)))
        .map(|string| text(string.0))
        .unwrap_or_else(|| format!("cg-{display}"))
}

fn displays() -> Result<Vec<DisplayInfo>, String> {
    let _pool = Pool::new();
    unsafe {
        let screens: Id = send(class(c"NSScreen"), c"screens");
        let count: usize = send(screens, c"count");
        let key = Owned::new(CFStringCreateWithCString(
            std::ptr::null(),
            c"NSScreenNumber".as_ptr(),
            UTF8,
        ))
        .ok_or("cannot create screen number key")?;
        let mut primary_height = 0.0;
        let mut result = Vec::with_capacity(count);
        for index in 0..count {
            let screen: Id = send_with(screens, c"objectAtIndex:", index);
            let frame: CgRect = send_struct(screen, c"frame");
            let visible: CgRect = send_struct(screen, c"visibleFrame");
            let insets: EdgeInsets = send_struct(screen, c"safeAreaInsets");
            let scale: f64 = send(screen, c"backingScaleFactor");
            let refresh: isize = send(screen, c"maximumFramesPerSecond");
            let description: Id = send(screen, c"deviceDescription");
            let number: Id = send_with(description, c"objectForKey:", key.0);
            let display: u32 = send(number, c"unsignedIntValue");
            if index == 0 {
                primary_height = frame.size.height;
            }
            let work_area = Rect::new(
                visible.origin.x as f32,
                (primary_height - visible.origin.y - visible.size.height) as f32,
                visible.size.width as f32,
                visible.size.height as f32,
            );
            result.push(DisplayInfo {
                display_id: display_uuid(display),
                frame: to_rect(CGDisplayBounds(display)),
                work_area,
                dock_rect: None,
                scale_factor: scale as f32,
                refresh_hz: refresh as f32,
                is_primary: display == CGMainDisplayID(),
                notch_inset_top: insets.top as f32,
            });
        }
        if result.is_empty() {
            return Err("no displays found".to_string());
        }
        Ok(result)
    }
}

fn is_regular_process(pid: i64, cache: &mut HashMap<i64, bool>) -> bool {
    *cache.entry(pid).or_insert_with(|| unsafe {
        let _pool = Pool::new();
        let app: Id = send_with(
            class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:",
            pid as i32,
        );
        !app.is_null() && send::<isize>(app, c"activationPolicy") == ACTIVATION_POLICY_REGULAR
    })
}

pub fn capture() -> Result<Capture, String> {
    let raw = raw_windows()?;
    let mut displays = displays()?;
    let mut menu_bar_visible = false;
    let mut dock_source = None;
    let dock_windows: Vec<Rect> = raw
        .iter()
        .filter(|w| w.owner_name == "Dock" && w.layer == DOCK_LAYER)
        .map(|w| w.bounds)
        .collect();
    for display in &mut displays {
        let menu_bar = raw.iter().find(|w| {
            w.owner_name == "Window Server"
                && w.layer == MENU_BAR_LAYER
                && w.bounds.x == display.frame.x
                && w.bounds.y == display.frame.y
                && w.bounds.width == display.frame.width
        });
        if let Some(bar) = menu_bar {
            menu_bar_visible |= display.is_primary;
            let top = display.work_area.top().max(bar.bounds.bottom());
            display.work_area.height = display.work_area.bottom() - top;
            display.work_area.y = top;
        }
        if let Some((rect, source)) =
            dock_rect_from(&display.frame, &display.work_area, &dock_windows)
        {
            display.dock_rect = Some(rect);
            dock_source = Some(source);
        }
    }

    let own_pid = i64::from(std::process::id());
    let mut regular = HashMap::new();
    let windows = raw
        .into_iter()
        .enumerate()
        .map(|(z_order, window)| {
            let regular_process = is_regular_process(window.pid, &mut regular);
            let covers_screen = displays
                .iter()
                .any(|d| window.bounds.overlap_area(&d.frame) >= d.frame.width * d.frame.height);
            let system_overlay = !regular_process && window.layer > 0 && covers_screen;
            let server_owned = window.owner_name == "Window Server";
            WindowSnapshot {
                id: window.id,
                bounds: window.bounds,
                z_order,
                is_visible: true,
                is_minimized: false,
                is_maximized: covers_work_area(&window.bounds, &displays, MAXIMIZED_TOLERANCE),
                is_transparent: system_overlay,
                alpha: window.alpha,
                is_click_through: server_owned && window.layer != MENU_BAR_LAYER,
                is_on_current_desktop: true,
                is_self: window.pid == own_pid,
                is_regular_app: regular_process
                    && window.layer == 0
                    && !HELPER_OWNERS.contains(&window.owner_name.as_str()),
                is_cloaked: false,
                owner_name: window.owner_name,
            }
        })
        .collect();

    Ok(Capture {
        displays,
        windows,
        dock_source,
        menu_bar_visible,
    })
}
