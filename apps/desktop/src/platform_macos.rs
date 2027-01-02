use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_ulong, c_void, CStr, CString};
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use pet_core::{
    covers_work_area, dock_rect_from, DisplayInfo, FullscreenGuard, FullscreenSignal, InputEvent,
    PlatformConvention, Point, Rect, StepOutput, WindowSnapshot,
};
use pet_render::{rasterize_frame_at, PetVisualFrame};

use crate::backend::{
    CursorSample, HotkeyId, HotkeyRegistrationResult, PlatformBackend, PlatformEnvironment,
    PlatformEvent,
};
use crate::menu::MenuItem;
use crate::menu_dispatch::{build_menu, MenuCommands, MenuSink};
use crate::native::{
    convert_pixels, hit_rect, picture_rect, raster_side, snap_picture, sprite_hit_rect,
    NativeShell, RenderGate,
};
use crate::shortcut::parse_shortcut;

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

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type HotKeyHandler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

const UTF8: u32 = 0x0800_0100;
const CF_NUMBER_SINT64: isize = 4;
const CF_NUMBER_FLOAT64: isize = 6;
const LIST_ON_SCREEN_ONLY: u32 = 1;
const LIST_INCLUDING_WINDOW: u32 = 8;
const LIST_EXCLUDE_DESKTOP: u32 = 16;
const DOCK_LAYER: i64 = 20;
const MENU_BAR_LAYER: i64 = 24;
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

const ACTIVATION_POLICY_REGULAR: isize = 0;
const ACTIVATION_POLICY_ACCESSORY: isize = 1;
const STYLE_NONACTIVATING_PANEL: usize = 1 << 7;
const BACKING_BUFFERED: usize = 2;
const FLOATING_WINDOW_LEVEL: isize = 3;
const BEHAVIOR_ALL_SPACES_STATIONARY_NO_FULLSCREEN: usize = 1 | (1 << 4) | (1 << 9);
const ANIMATION_BEHAVIOR_NONE: isize = 2;
const EVENT_APPKIT_DEFINED: usize = 13;
const EVENT_APPLICATION_DEFINED: usize = 15;
const EVENT_MASK_ANY: usize = usize::MAX;
const VARIABLE_STATUS_ITEM_LENGTH: f64 = -1.0;
const CONTROL_STATE_ON: isize = 1;

const SESSION_STATE_COMBINED: i32 = 0;
const MOUSE_BUTTON_LEFT: u32 = 0;
const FLAG_MASK_SHIFT: u64 = 0x0002_0000;
const ANY_INPUT_EVENT: u32 = u32::MAX;
const ALPHA_PREMULTIPLIED_LAST: u32 = 1;

const HOTKEY_SIGNATURE: u32 = u32::from_be_bytes(*b"d2pt");
const EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const EVENT_HOTKEY_PRESSED: u32 = 5;
const PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const TYPE_HOTKEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const HOTKEY_EXCLUSIVE: u32 = 1;
const SUMMON_ID: u32 = 1;
const HIDE_ID: u32 = 2;

const INPUT_CLOCK_BASE_MS: u64 = 1 << 40;
const ENVIRONMENT_TTL: Duration = Duration::from_secs(5);
const FULLSCREEN_SETTLE: Duration = Duration::from_millis(700);
const FULLSCREEN_RECHECK: Duration = Duration::from_secs(1);
const ACTIVE_WINDOW_INTERVAL: Duration = Duration::from_millis(500);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopDefaultMode: CfRef;
    fn CFRelease(value: CfRef);
    fn CFArrayGetCount(array: CfRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
    fn CFDictionaryGetValue(dictionary: CfRef, key: CfRef) -> CfRef;
    fn CFBooleanGetValue(boolean: CfRef) -> u8;
    fn CFNumberGetValue(number: CfRef, kind: isize, out: *mut c_void) -> u8;
    fn CFStringGetCString(string: CfRef, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFStringCreateWithCString(allocator: CfRef, text: *const c_char, encoding: u32) -> CfRef;
    fn CFUUIDCreateString(allocator: CfRef, uuid: CfRef) -> CfRef;
    fn CFDataCreate(allocator: CfRef, bytes: *const u8, length: isize) -> CfRef;
    fn CFTimeZoneCopySystem() -> CfRef;
    fn CFTimeZoneGetSecondsFromGMT(zone: CfRef, at: f64) -> f64;
    fn CFAbsoluteTimeGetCurrent() -> f64;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> CfRef;
    fn AXUIElementCopyAttributeValue(element: CfRef, attribute: CfRef, value: *mut CfRef) -> i32;
    fn AXValueGetValue(value: CfRef, kind: u32, out: *mut c_void) -> u8;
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
    fn CGEventGetLocation(event: CfRef) -> CgPoint;
    fn CGMainDisplayID() -> u32;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGDataProviderCreateWithCFData(data: CfRef) -> CfRef;
    fn CGColorSpaceCreateDeviceRGB() -> CfRef;
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: CfRef,
        bitmap_info: u32,
        provider: CfRef,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> CfRef;
}

#[link(name = "ColorSync", kind = "framework")]
extern "C" {
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> CfRef;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CfRef;
    fn IOPSGetProvidingPowerSourceType(snapshot: CfRef) -> CfRef;
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {
    static NSProcessInfoPowerStateDidChangeNotification: Id;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSApplicationDidChangeScreenParametersNotification: Id;
    static NSWorkspaceDidWakeNotification: Id;
    static NSWorkspaceDidActivateApplicationNotification: Id;
    static NSWorkspaceActiveSpaceDidChangeNotification: Id;
    static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: Id;
}

#[link(name = "QuartzCore", kind = "framework")]
extern "C" {}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: HotKeyHandler,
        type_count: c_ulong,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hotkey: *mut c_void) -> i32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        buffer_size: c_ulong,
        actual_size: *mut c_ulong,
        out: *mut c_void,
    ) -> i32;
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, method: *const c_void, types: *const c_char) -> bool;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

macro_rules! msg {
    ($receiver:expr, $selector:literal $(, $argument:expr => $kind:ty)*; $result:ty) => {{
        let function: unsafe extern "C" fn(Id, Sel $(, $kind)*) -> $result =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        function($receiver, sel_registerName($selector.as_ptr()) $(, $argument)*)
    }};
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

#[derive(Default)]
struct Signals {
    events: Vec<PlatformEvent>,
    screens_changed: bool,
    front_changed: bool,
    environment_changed: bool,
}

#[derive(Default)]
struct Menus {
    pet: Option<Id>,
    commands: MenuCommands,
}

thread_local! {
    static SIGNALS: RefCell<Signals> = RefCell::default();
    static MENUS: RefCell<Menus> = RefCell::default();
}

unsafe fn class(name: &CStr) -> Id {
    objc_getClass(name.as_ptr())
}

#[cfg(target_arch = "aarch64")]
unsafe fn send_struct<R>(receiver: Id, selector: &CStr) -> R {
    let function: unsafe extern "C" fn(Id, Sel) -> R =
        std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
    function(receiver, sel_registerName(selector.as_ptr()))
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

unsafe fn application() -> Id {
    msg!(class(c"NSApplication"), c"sharedApplication"; Id)
}

unsafe fn workspace() -> Id {
    msg!(class(c"NSWorkspace"), c"sharedWorkspace"; Id)
}

unsafe fn post_wake() {
    let _pool = Pool::new();
    let event: Id = msg!(
        class(c"NSEvent"),
        c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:",
        EVENT_APPLICATION_DEFINED => usize,
        CgPoint::default() => CgPoint,
        0 => usize,
        0.0 => f64,
        0 => isize,
        null_mut() => Id,
        0 => i16,
        0 => isize,
        0 => isize;
        Id
    );
    msg!(application(), c"postEvent:atStart:", event => Id, false => bool; ());
}

fn signal(apply: impl FnOnce(&mut Signals)) {
    SIGNALS.with(|signals| apply(&mut signals.borrow_mut()));
    unsafe { post_wake() }
}

unsafe extern "C" fn screens_changed(_: Id, _: Sel, _: Id) {
    signal(|signals| signals.screens_changed = true);
}

unsafe extern "C" fn system_woke(_: Id, _: Sel, _: Id) {
    signal(|signals| {
        signals.events.push(PlatformEvent::SleepResumed);
        signals.front_changed = true;
        signals.screens_changed = true;
        signals.environment_changed = true;
    });
}

unsafe extern "C" fn front_changed(_: Id, _: Sel, _: Id) {
    signal(|signals| signals.front_changed = true);
}

unsafe extern "C" fn accessibility_changed(_: Id, _: Sel, _: Id) {
    signal(|signals| signals.environment_changed = true);
}

unsafe extern "C" fn hotkey_pressed(
    _next: *mut c_void,
    event: *mut c_void,
    _data: *mut c_void,
) -> i32 {
    let mut hotkey = HotKeyId::default();
    let status = GetEventParameter(
        event,
        PARAM_DIRECT_OBJECT,
        TYPE_HOTKEY_ID,
        null_mut(),
        size_of::<HotKeyId>() as c_ulong,
        null_mut(),
        (&mut hotkey as *mut HotKeyId).cast(),
    );
    let pressed = match (status, hotkey.signature, hotkey.id) {
        (0, HOTKEY_SIGNATURE, SUMMON_ID) => HotkeyId::Summon,
        (0, HOTKEY_SIGNATURE, HIDE_ID) => HotkeyId::Hide,
        _ => return 0,
    };
    signal(|signals| signals.events.push(PlatformEvent::Hotkey(pressed)));
    0
}

type ActionMethod = unsafe extern "C" fn(Id, Sel, Id);

unsafe fn register_class(
    name: &CStr,
    superclass: &CStr,
    actions: &[(&CStr, ActionMethod)],
    queries: &[(&CStr, unsafe extern "C" fn(Id, Sel, Id) -> bool)],
) -> Id {
    let existing = class(name);
    if !existing.is_null() {
        return existing;
    }
    let created = objc_allocateClassPair(class(superclass), name.as_ptr(), 0);
    for &(selector, method) in actions {
        class_addMethod(
            created,
            sel_registerName(selector.as_ptr()),
            method as *const c_void,
            c"v@:@".as_ptr(),
        );
    }
    for &(selector, method) in queries {
        class_addMethod(
            created,
            sel_registerName(selector.as_ptr()),
            method as *const c_void,
            c"c@:@".as_ptr(),
        );
    }
    objc_registerClassPair(created);
    created
}

unsafe fn observer_class() -> Id {
    register_class(
        c"Desk2petObserver",
        c"NSObject",
        &[
            (c"screensChanged:", screens_changed),
            (c"systemWoke:", system_woke),
            (c"frontChanged:", front_changed),
            (c"accessibilityChanged:", accessibility_changed),
        ],
        &[],
    )
}

fn push(event: PlatformEvent) {
    signal(|signals| signals.events.push(event));
}

unsafe fn event_point(event: Id) -> Option<Point> {
    let source: CfRef = msg!(event, c"CGEvent"; CfRef);
    (!source.is_null()).then(|| {
        let at = CGEventGetLocation(source);
        Point::new(at.x as f32, at.y as f32)
    })
}

unsafe extern "C" fn accepts_first_mouse(_: Id, _: Sel, _: Id) -> bool {
    true
}

unsafe extern "C" fn mouse_down(_: Id, _: Sel, event: Id) {
    if let Some(at) = event_point(event) {
        push(PlatformEvent::PointerDown(at));
    }
}

unsafe extern "C" fn mouse_dragged(_: Id, _: Sel, event: Id) {
    if let Some(at) = event_point(event) {
        push(PlatformEvent::PointerMove(at));
    }
}

unsafe extern "C" fn mouse_up(_: Id, _: Sel, event: Id) {
    if let Some(at) = event_point(event) {
        push(PlatformEvent::PointerUp(at));
    }
}

unsafe extern "C" fn right_mouse_down(view: Id, _: Sel, event: Id) {
    push(PlatformEvent::Pointer(InputEvent::SecondaryDown));
    if let Some(menu) = MENUS.with(|menus| menus.borrow().pet) {
        msg!(
            class(c"NSMenu"),
            c"popUpContextMenu:withEvent:forView:",
            menu => Id,
            event => Id,
            view => Id;
            ()
        );
    }
}

unsafe fn input_view_class() -> Id {
    register_class(
        c"D2pInputView",
        c"NSView",
        &[
            (c"mouseDown:", mouse_down),
            (c"mouseDragged:", mouse_dragged),
            (c"mouseUp:", mouse_up),
            (c"rightMouseDown:", right_mouse_down),
        ],
        &[(c"acceptsFirstMouse:", accepts_first_mouse)],
    )
}

unsafe extern "C" fn menu_chosen(_: Id, _: Sel, sender: Id) {
    let tag = msg!(sender, c"tag"; isize);
    let action = u32::try_from(tag)
        .ok()
        .and_then(|id| MENUS.with(|menus| menus.borrow().commands.action(id)));
    if let Some(action) = action {
        push(PlatformEvent::MenuAction(action));
    }
}

unsafe fn menu_target_class() -> Id {
    register_class(
        c"D2pMenuTarget",
        c"NSObject",
        &[
            (c"choose:", menu_chosen),
            (c"changePreference:", preferences::changed),
            (c"selectPet:", preferences::select_pet),
            (c"resizePet:", preferences::size_changed),
            (c"toggleGuide:", preferences::toggle_guide),
        ],
        &[],
    )
}

unsafe fn string(text: &str) -> Option<Owned> {
    let text = CString::new(text).ok()?;
    Owned::new(CFStringCreateWithCString(null(), text.as_ptr(), UTF8))
}

struct NativeMenus {
    target: Id,
}

impl NativeMenus {
    unsafe fn entry(item: &MenuItem, action: Sel) -> Id {
        let (Some(title), Some(key)) = (string(&item.label), string("")) else {
            return null_mut();
        };
        let entry: Id = msg!(
            msg!(class(c"NSMenuItem"), c"alloc"; Id),
            c"initWithTitle:action:keyEquivalent:",
            title.0 => CfRef,
            action => Sel,
            key.0 => CfRef;
            Id
        );
        msg!(entry, c"setEnabled:", item.enabled => bool; ());
        if item.checked {
            msg!(entry, c"setState:", CONTROL_STATE_ON => isize; ());
        }
        entry
    }

    unsafe fn append(menu: Id, entry: Id) {
        if !entry.is_null() {
            msg!(menu, c"addItem:", entry => Id; ());
            msg!(entry, c"release"; ());
        }
    }
}

impl MenuSink for NativeMenus {
    type Menu = Id;

    fn menu(&mut self) -> Id {
        unsafe {
            let menu: Id = msg!(msg!(class(c"NSMenu"), c"alloc"; Id), c"init"; Id);
            msg!(menu, c"setAutoenablesItems:", false => bool; ());
            menu
        }
    }

    fn command(&mut self, menu: &mut Id, item: &MenuItem, id: u32) {
        unsafe {
            let action = if id == 0 {
                null_mut()
            } else {
                sel_registerName(c"choose:".as_ptr())
            };
            let entry = Self::entry(item, action);
            if !entry.is_null() {
                msg!(entry, c"setTarget:", self.target => Id; ());
                msg!(entry, c"setTag:", id as isize => isize; ());
            }
            Self::append(*menu, entry);
        }
    }

    fn submenu(&mut self, menu: &mut Id, item: &MenuItem, child: Id) {
        unsafe {
            let entry = Self::entry(item, null_mut());
            if !entry.is_null() {
                msg!(entry, c"setSubmenu:", child => Id; ());
            }
            msg!(child, c"release"; ());
            Self::append(*menu, entry);
        }
    }
}

unsafe fn status_item() -> Id {
    let bar: Id = msg!(class(c"NSStatusBar"), c"systemStatusBar"; Id);
    let item: Id = msg!(bar, c"statusItemWithLength:", VARIABLE_STATUS_ITEM_LENGTH => f64; Id);
    msg!(item, c"retain"; Id);
    let button: Id = msg!(item, c"button"; Id);
    if let (Some(symbol), Some(name)) = (string("pawprint.fill"), string("desk2pet")) {
        let image: Id = msg!(
            class(c"NSImage"),
            c"imageWithSystemSymbolName:accessibilityDescription:",
            symbol.0 => CfRef,
            name.0 => CfRef;
            Id
        );
        if image.is_null() {
            msg!(button, c"setTitle:", name.0 => CfRef; ());
        } else {
            msg!(button, c"setImage:", image => Id; ());
        }
        msg!(button, c"setToolTip:", name.0 => CfRef; ());
    }
    item
}

unsafe extern "C" fn reopen(_: Id, _: Sel, _: Id, _: bool) -> bool {
    signal(|signals| {
        signals.events.extend([
            PlatformEvent::MenuAction(crate::backend::MenuAction::SummonPet),
            PlatformEvent::MenuAction(crate::backend::MenuAction::OpenSettings),
        ]);
    });
    false
}

unsafe fn observe() -> Id {
    let observer_type = observer_class();
    class_addMethod(
        observer_type,
        sel_registerName(c"applicationShouldHandleReopen:hasVisibleWindows:".as_ptr()),
        reopen as *const c_void,
        c"c@:@c".as_ptr(),
    );
    let observer: Id = msg!(msg!(observer_type, c"alloc"; Id), c"init"; Id);
    msg!(application(), c"setDelegate:", observer => Id; ());
    let local: Id = msg!(class(c"NSNotificationCenter"), c"defaultCenter"; Id);
    let shared: Id = msg!(workspace(), c"notificationCenter"; Id);
    let subscriptions: [(Id, &CStr, Id); 6] = [
        (
            local,
            c"screensChanged:",
            NSApplicationDidChangeScreenParametersNotification,
        ),
        (
            local,
            c"accessibilityChanged:",
            NSProcessInfoPowerStateDidChangeNotification,
        ),
        (shared, c"systemWoke:", NSWorkspaceDidWakeNotification),
        (
            shared,
            c"frontChanged:",
            NSWorkspaceDidActivateApplicationNotification,
        ),
        (
            shared,
            c"frontChanged:",
            NSWorkspaceActiveSpaceDidChangeNotification,
        ),
        (
            shared,
            c"accessibilityChanged:",
            NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
        ),
    ];
    for (center, selector, name) in subscriptions {
        msg!(
            center,
            c"addObserver:selector:name:object:",
            observer => Id,
            sel_registerName(selector.as_ptr()) => Sel,
            name => Id,
            null_mut() => Id;
            ()
        );
    }
    observer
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

fn raw_windows() -> Vec<RawWindow> {
    unsafe {
        let Some(list) = Owned::new(CGWindowListCopyWindowInfo(
            LIST_ON_SCREEN_ONLY | LIST_EXCLUDE_DESKTOP,
            0,
        )) else {
            return Vec::new();
        };
        (0..CFArrayGetCount(list.0))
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
            .collect()
    }
}

fn window_bounds(id: u64) -> Option<Rect> {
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
        .and_then(|uuid| Owned::new(CFUUIDCreateString(null(), uuid.0)))
        .map(|string| text(string.0))
        .unwrap_or_else(|| format!("cg-{display}"))
}

fn screens() -> Vec<DisplayInfo> {
    let _pool = Pool::new();
    unsafe {
        let screens: Id = msg!(class(c"NSScreen"), c"screens"; Id);
        let count = msg!(screens, c"count"; usize);
        let Some(key) = Owned::new(CFStringCreateWithCString(
            null(),
            c"NSScreenNumber".as_ptr(),
            UTF8,
        )) else {
            return Vec::new();
        };
        let mut primary_height = 0.0;
        let mut result = Vec::with_capacity(count);
        for index in 0..count {
            let screen: Id = msg!(screens, c"objectAtIndex:", index => usize; Id);
            let frame: CgRect = send_struct(screen, c"frame");
            let visible: CgRect = send_struct(screen, c"visibleFrame");
            let insets: EdgeInsets = send_struct(screen, c"safeAreaInsets");
            let scale = msg!(screen, c"backingScaleFactor"; f64);
            let refresh = msg!(screen, c"maximumFramesPerSecond"; isize);
            let description: Id = msg!(screen, c"deviceDescription"; Id);
            let number: Id = msg!(description, c"objectForKey:", key.0 => CfRef; Id);
            let display = msg!(number, c"unsignedIntValue"; u32);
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
        result
    }
}

fn displays_and_menu_bar(raw: &[RawWindow]) -> (Vec<DisplayInfo>, bool) {
    let mut displays = screens();
    let mut menu_bar_visible = false;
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
        display.dock_rect =
            dock_rect_from(&display.frame, &display.work_area, &dock_windows).map(|(rect, _)| rect);
    }
    (displays, menu_bar_visible)
}

fn is_regular_process(pid: i64, cache: &mut HashMap<i64, bool>) -> bool {
    *cache.entry(pid).or_insert_with(|| unsafe {
        let _pool = Pool::new();
        let app: Id = msg!(
            class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:",
            pid as i32 => i32;
            Id
        );
        !app.is_null() && msg!(app, c"activationPolicy"; isize) == ACTIVATION_POLICY_REGULAR
    })
}

fn ax_attr(element: CfRef, name: &CStr) -> Option<Owned> {
    let key = Owned::new(unsafe { CFStringCreateWithCString(null(), name.as_ptr(), UTF8) })?;
    let mut out: CfRef = null();
    let status = unsafe { AXUIElementCopyAttributeValue(element, key.0, &mut out) };
    (status == 0).then(|| Owned::new(out)).flatten()
}

fn ax_rect(element: CfRef) -> Option<Rect> {
    const AX_VALUE_CGPOINT: u32 = 1;
    const AX_VALUE_CGSIZE: u32 = 2;
    let pos_val = ax_attr(element, c"AXPosition")?;
    let size_val = ax_attr(element, c"AXSize")?;
    let mut pt = CgPoint::default();
    let mut sz = CgSize::default();
    let ok = unsafe {
        AXValueGetValue(
            pos_val.0,
            AX_VALUE_CGPOINT,
            (&mut pt as *mut CgPoint).cast(),
        ) != 0
            && AXValueGetValue(size_val.0, AX_VALUE_CGSIZE, (&mut sz as *mut CgSize).cast()) != 0
    };
    ok.then(|| Rect::new(pt.x as f32, pt.y as f32, sz.width as f32, sz.height as f32))
}

fn ax_container_role(role: &str) -> bool {
    matches!(
        role,
        "AXGroup"
            | "AXScrollArea"
            | "AXSplitGroup"
            | "AXOutline"
            | "AXTable"
            | "AXToolbar"
            | "AXTabGroup"
            | "AXWebArea"
            | "AXTextArea"
            | "AXLayoutArea"
            | "AXSheet"
            | "AXDrawer"
    )
}

fn collect_ax_boxes(
    element: CfRef,
    parent_bounds: Rect,
    depth: u8,
    deadline: Instant,
    out: &mut Vec<Rect>,
) {
    if depth > 5 || out.len() >= 18 || Instant::now() >= deadline {
        return;
    }
    if depth > 0 {
        if let Some(role_val) = ax_attr(element, c"AXRole") {
            let role = unsafe { text(role_val.0) };
            if ax_container_role(&role) {
                if let Some(bounds) = ax_rect(element) {
                    let inside = bounds.left() >= parent_bounds.left() - 2.0
                        && bounds.top() >= parent_bounds.top() - 2.0
                        && bounds.right() <= parent_bounds.right() + 2.0
                        && bounds.bottom() <= parent_bounds.bottom() + 2.0;
                    let distinct_from_parent = (parent_bounds.width - bounds.width).abs() >= 16.0
                        || (parent_bounds.height - bounds.height).abs() >= 16.0;
                    let duplicate = out.iter().any(|prev| {
                        (prev.x - bounds.x).abs() < 12.0
                            && (prev.y - bounds.y).abs() < 12.0
                            && (prev.width - bounds.width).abs() < 12.0
                            && (prev.height - bounds.height).abs() < 12.0
                    });
                    if inside
                        && distinct_from_parent
                        && !duplicate
                        && bounds.width >= 80.0
                        && bounds.height >= 48.0
                    {
                        out.push(bounds);
                    }
                }
            }
        }
    }
    let Some(children) = ax_attr(element, c"AXChildren") else {
        return;
    };
    let count = unsafe { CFArrayGetCount(children.0) }.min(32);
    for i in 0..count {
        if out.len() >= 18 || Instant::now() >= deadline {
            break;
        }
        let child = unsafe { CFArrayGetValueAtIndex(children.0, i) };
        if !child.is_null() {
            collect_ax_boxes(child, parent_bounds, depth + 1, deadline, out);
        }
    }
}

fn frontmost_ax_boxes(pid: i64, parent_id: u64, parent_bounds: Rect) -> Vec<Rect> {
    if unsafe { AXIsProcessTrusted() } == 0 {
        return Vec::new();
    }
    let Some(app) = Owned::new(unsafe { AXUIElementCreateApplication(pid as i32) }) else {
        return Vec::new();
    };
    let Some(win) = ax_attr(app.0, c"AXFocusedWindow").or_else(|| ax_attr(app.0, c"AXMainWindow"))
    else {
        return Vec::new();
    };
    if let Some(frame) = ax_rect(win.0) {
        if frame.overlap_area(&parent_bounds) <= 0.0 {
            return Vec::new();
        }
    }
    let _ = parent_id;
    let mut boxes = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(3);
    collect_ax_boxes(win.0, parent_bounds, 0, deadline, &mut boxes);
    boxes
}

fn snapshot_windows(raw: Vec<RawWindow>, displays: &[DisplayInfo]) -> Vec<WindowSnapshot> {
    let own_pid = i64::from(std::process::id());
    let mut regular = HashMap::new();
    let mut front_candidate: Option<(i64, u64, usize, String, Rect)> = None;
    let mut snapshots: Vec<WindowSnapshot> = raw
        .into_iter()
        .enumerate()
        .map(|(z_order, window)| {
            let regular_process = is_regular_process(window.pid, &mut regular);
            let covers_screen = displays
                .iter()
                .any(|d| window.bounds.overlap_area(&d.frame) >= d.frame.width * d.frame.height);
            let system_overlay = !regular_process && window.layer > 0 && covers_screen;
            let server_owned = window.owner_name == "Window Server";
            let is_helper = HELPER_OWNERS.contains(&window.owner_name.as_str());
            let is_floating_panel = window.layer == FLOATING_WINDOW_LEVEL as i64
                && !is_helper
                && !server_owned
                && !system_overlay
                && !covers_screen
                && window.pid != own_pid
                && window.bounds.width >= pet_core::MIN_BOX_WIDTH
                && window.bounds.height >= pet_core::MIN_BOX_HEIGHT
                && window.alpha >= 0.5;
            let is_desktop_widget = window.layer < 0
                && matches!(
                    window.owner_name.as_str(),
                    "Notification Center" | "알림 센터"
                )
                && !covers_screen
                && window.bounds.width >= 80.0
                && window.bounds.height >= 50.0
                && window.alpha >= 0.5;
            let is_regular_window = regular_process && window.layer == 0 && !is_helper;
            if front_candidate.is_none()
                && is_regular_window
                && window.pid != own_pid
                && window.bounds.width >= pet_core::MIN_PERCH_WIDTH
                && window.bounds.height >= pet_core::MIN_PERCH_HEIGHT
            {
                front_candidate = Some((
                    window.pid,
                    window.id,
                    z_order,
                    window.owner_name.clone(),
                    window.bounds,
                ));
            }
            WindowSnapshot {
                id: window.id,
                bounds: window.bounds,
                z_order,
                is_visible: true,
                is_minimized: false,
                is_maximized: covers_work_area(&window.bounds, displays, MAXIMIZED_TOLERANCE),
                is_transparent: system_overlay,
                alpha: window.alpha,
                is_click_through: server_owned && window.layer != MENU_BAR_LAYER,
                is_on_current_desktop: true,
                is_self: window.pid == own_pid,
                is_regular_app: is_regular_window || is_floating_panel || is_desktop_widget,
                is_cloaked: false,
                owner_name: window.owner_name,
                is_box: is_floating_panel || is_desktop_widget,
                parent_window_id: None,
            }
        })
        .collect();
    if let Some((pid, parent_id, z_order, owner_name, parent_bounds)) = front_candidate {
        for (idx, bounds) in frontmost_ax_boxes(pid, parent_id, parent_bounds)
            .into_iter()
            .enumerate()
        {
            snapshots.push(WindowSnapshot {
                id: (1u64 << 62) | ((parent_id & 0x0fff_ffff) << 12) | (idx as u64 + 1),
                owner_name: owner_name.clone(),
                bounds,
                z_order,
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
                parent_window_id: Some(parent_id),
            });
        }
    }
    snapshots
}

fn main_display_height() -> f64 {
    unsafe { CGDisplayBounds(CGMainDisplayID()).size.height }
}

struct Panel {
    window: Id,
    frame: Option<Rect>,
    shown: bool,
}

impl Panel {
    unsafe fn new(ignores_mouse: bool) -> Result<Self, String> {
        let allocated: Id = msg!(class(c"NSPanel"), c"alloc"; Id);
        let window: Id = msg!(
            allocated,
            c"initWithContentRect:styleMask:backing:defer:",
            CgRect { origin: CgPoint::default(), size: CgSize { width: 1.0, height: 1.0 } } => CgRect,
            STYLE_NONACTIVATING_PANEL => usize,
            BACKING_BUFFERED => usize,
            false => bool;
            Id
        );
        if window.is_null() {
            return Err("cannot create the pet window".to_string());
        }
        let clear: Id = msg!(class(c"NSColor"), c"clearColor"; Id);
        msg!(window, c"setReleasedWhenClosed:", false => bool; ());
        msg!(window, c"setOpaque:", false => bool; ());
        msg!(window, c"setBackgroundColor:", clear => Id; ());
        msg!(window, c"setHasShadow:", false => bool; ());
        msg!(window, c"setIgnoresMouseEvents:", ignores_mouse => bool; ());
        msg!(window, c"setHidesOnDeactivate:", false => bool; ());
        msg!(window, c"setLevel:", FLOATING_WINDOW_LEVEL => isize; ());
        msg!(
            window,
            c"setCollectionBehavior:",
            BEHAVIOR_ALL_SPACES_STATIONARY_NO_FULLSCREEN => usize;
            ()
        );
        msg!(window, c"setAnimationBehavior:", ANIMATION_BEHAVIOR_NONE => isize; ());
        Ok(Self {
            window,
            frame: None,
            shown: false,
        })
    }

    fn place(&mut self, rect: Rect) {
        if self.frame == Some(rect) {
            return;
        }
        self.frame = Some(rect);
        let frame = CgRect {
            origin: CgPoint {
                x: f64::from(rect.x),
                y: main_display_height() - f64::from(rect.bottom()),
            },
            size: CgSize {
                width: f64::from(rect.width),
                height: f64::from(rect.height),
            },
        };
        unsafe {
            msg!(self.window, c"setFrame:display:", frame => CgRect, false => bool; ());
        }
    }

    fn refresh(&mut self) {
        self.frame = None;
        self.shown = unsafe { msg!(self.window, c"isVisible"; bool) };
    }

    fn show(&mut self) {
        if !std::mem::replace(&mut self.shown, true) {
            unsafe { msg!(self.window, c"orderFrontRegardless"; ()) }
        }
    }

    fn hide(&mut self) {
        if std::mem::replace(&mut self.shown, false) {
            unsafe { msg!(self.window, c"orderOut:", null_mut() => Id; ()) }
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _pool = Pool::new();
        self.hide();
        unsafe {
            msg!(self.window, c"close"; ());
            msg!(self.window, c"release"; ());
        }
    }
}

#[derive(Default)]
struct FullscreenWatch {
    front: (i32, usize),
    next: Option<Instant>,
    covering: bool,
}

impl FullscreenWatch {
    fn check(&mut self, front: (i32, usize), notified: bool) -> Option<PlatformEvent> {
        let now = Instant::now();
        let changed = notified || front != self.front;
        if !changed && self.next.is_none_or(|at| now < at) {
            return None;
        }
        self.front = front;
        let raw = raw_windows();
        let (displays, menu_bar_visible) = displays_and_menu_bar(&raw);
        let windows = snapshot_windows(raw, &displays);
        let mut guard = FullscreenGuard::new();
        guard.evaluate_borderless_fullscreen(&windows, &displays, menu_bar_visible);
        let covering = guard.is_hidden();
        self.next = if changed {
            Some(now + FULLSCREEN_SETTLE)
        } else {
            covering.then(|| now + FULLSCREEN_RECHECK)
        };
        let was_covering = std::mem::replace(&mut self.covering, covering);
        (covering || was_covering).then_some(PlatformEvent::Fullscreen(
            FullscreenSignal::Borderless {
                windows,
                menu_bar_visible,
            },
        ))
    }
}

unsafe fn image_from_rgba(buffer: pet_render::RgbaBuffer) -> Option<Owned> {
    let bytes = convert_pixels(buffer.data, false);
    let data = Owned::new(CFDataCreate(null(), bytes.as_ptr(), bytes.len() as isize))?;
    let provider = Owned::new(CGDataProviderCreateWithCFData(data.0))?;
    let space = Owned::new(CGColorSpaceCreateDeviceRGB())?;
    Owned::new(CGImageCreate(
        buffer.width as usize,
        buffer.height as usize,
        8,
        32,
        buffer.width as usize * 4,
        space.0,
        ALPHA_PREMULTIPLIED_LAST,
        provider.0,
        null(),
        false,
        0,
    ))
}

unsafe fn image(frame: &PetVisualFrame, side: u32, offset: [f32; 2]) -> Option<Owned> {
    image_from_rgba(rasterize_frame_at(frame, side, side, offset))
}

struct Picture {
    picture: Panel,
    gate: RenderGate,
    layer: Id,
}
impl Picture {
    fn new() -> Result<Self, String> {
        let _pool = Pool::new();
        unsafe {
            let picture = Panel::new(true)?;
            let layer: Id = msg!(class(c"CALayer"), c"layer"; Id);
            let view: Id = msg!(picture.window, c"contentView"; Id);
            msg!(view, c"setLayer:", layer => Id; ());
            msg!(view, c"setWantsLayer:", true => bool; ());
            Ok(Self {
                picture,
                layer,
                gate: RenderGate::default(),
            })
        }
    }
    fn draw(&mut self, frame: &PetVisualFrame, side: u32, scale: f32, offset: [f32; 2]) -> bool {
        self.draw_rgba(rasterize_frame_at(frame, side, side, offset), scale)
    }

    fn draw_rgba(&mut self, rgba: pet_render::RgbaBuffer, scale: f32) -> bool {
        unsafe {
            let Some(image) = image_from_rgba(rgba) else {
                return false;
            };
            let transaction = class(c"CATransaction");
            msg!(transaction, c"begin"; ());
            msg!(transaction, c"setDisableActions:", true => bool; ());
            msg!(self.layer, c"setContentsScale:", f64::from(scale) => f64; ());
            msg!(self.layer, c"setContents:", image.0 => CfRef; ());
            msg!(transaction, c"commit"; ());
            msg!(transaction, c"flush"; ());
        }
        true
    }
}

pub struct MacBackend {
    observer: Id,
    pictures: Vec<Picture>,
    toy_picture: Option<Picture>,
    input: Panel,
    menu_target: Id,
    status: Option<Id>,
    displays: Vec<DisplayInfo>,
    announced: Vec<DisplayInfo>,
    hotkeys: Vec<*mut c_void>,
    hotkey_handler: *mut c_void,
    clock: Instant,
    environment: Option<(Instant, PlatformEnvironment)>,
    fullscreen: FullscreenWatch,
    active_window: Option<Rect>,
    active_checked: Option<Instant>,
    poll_hz: u16,
    frames: u64,
    hint: Option<(Panel, Id, &'static str)>,
    preferences: preferences::Preferences,
    settings_requests: u64,
    sprite_pack: Option<std::sync::Arc<pet_render::SpritePack>>,
    sound_cache: HashMap<pet_core::SoundCue, Vec<u8>>,
    active_sound: Option<Id>,
}

impl MacBackend {
    pub fn new() -> Result<Self, String> {
        let _pool = Pool::new();
        unsafe {
            if !msg!(class(c"NSThread"), c"isMainThread"; bool) {
                return Err("the native window mode must start on the main thread".to_string());
            }
            let app = application();
            msg!(app, c"setActivationPolicy:", ACTIVATION_POLICY_ACCESSORY => isize; bool);
            msg!(app, c"finishLaunching"; ());
            let displays = displays_and_menu_bar(&raw_windows()).0;
            if displays.is_empty() {
                return Err("no displays found".to_string());
            }
            let picture = Picture::new()?;
            let input = Panel::new(true)?;
            let input_view: Id = msg!(
                msg!(input_view_class(), c"alloc"; Id),
                c"initWithFrame:",
                CgRect::default() => CgRect;
                Id
            );
            let menu_target: Id = msg!(msg!(menu_target_class(), c"alloc"; Id), c"init"; Id);
            if input_view.is_null() || menu_target.is_null() {
                return Err("cannot create the pet input view".to_string());
            }
            msg!(input.window, c"setContentView:", input_view => Id; ());
            msg!(input_view, c"release"; ());
            Ok(Self {
                observer: observe(),
                pictures: vec![picture],
                toy_picture: None,
                input,
                menu_target,
                status: None,
                announced: displays.clone(),
                displays,

                hotkeys: Vec::new(),
                hotkey_handler: null_mut(),
                clock: Instant::now(),
                environment: None,
                fullscreen: FullscreenWatch::default(),
                active_window: None,
                active_checked: None,
                poll_hz: 0,
                frames: 0,
                hint: None,
                preferences: preferences::Preferences::default(),
                settings_requests: 0,
                sprite_pack: None,
                sound_cache: HashMap::new(),
                active_sound: None,
            })
        }
    }

    fn scale_of(&self, display_id: &str) -> f32 {
        self.displays
            .iter()
            .find(|d| d.display_id == display_id)
            .or_else(|| self.displays.iter().find(|d| d.is_primary))
            .map_or(1.0, |d| d.scale_factor)
    }

    fn unregister_hotkeys(&mut self) {
        for hotkey in self.hotkeys.drain(..) {
            unsafe {
                UnregisterEventHotKey(hotkey);
            }
        }
    }

    fn install_hotkey_handler(&mut self) -> bool {
        if !self.hotkey_handler.is_null() {
            return true;
        }
        let pressed = EventTypeSpec {
            class: EVENT_CLASS_KEYBOARD,
            kind: EVENT_HOTKEY_PRESSED,
        };
        unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                hotkey_pressed,
                1,
                &pressed,
                null_mut(),
                &mut self.hotkey_handler,
            ) == 0
        }
    }

    fn register_hotkey(&mut self, text: &str, id: u32) -> bool {
        let Some(shortcut) = parse_shortcut(text) else {
            return false;
        };
        let mut hotkey = null_mut();
        let status = unsafe {
            RegisterEventHotKey(
                shortcut.mac_key_code(),
                shortcut.carbon_modifiers(),
                HotKeyId {
                    signature: HOTKEY_SIGNATURE,
                    id,
                },
                GetApplicationEventTarget(),
                HOTKEY_EXCLUSIVE,
                &mut hotkey,
            )
        };
        if status != 0 {
            return false;
        }
        self.hotkeys.push(hotkey);
        true
    }

    fn watch_desktop(&mut self, notified: bool, events: &mut Vec<PlatformEvent>) {
        let (pid, options) = unsafe {
            let front: Id = msg!(workspace(), c"frontmostApplication"; Id);
            let pid = if front.is_null() {
                0
            } else {
                msg!(front, c"processIdentifier"; i32)
            };
            (
                pid,
                msg!(application(), c"currentSystemPresentationOptions"; usize),
            )
        };
        let switched = notified || pid != self.fullscreen.front.0;
        events.extend(self.fullscreen.check((pid, options), notified));
        let due = self
            .active_checked
            .is_none_or(|at| at.elapsed() >= ACTIVE_WINDOW_INTERVAL);
        if !switched && !due {
            return;
        }
        self.active_checked = Some(Instant::now());
        let active = raw_windows()
            .into_iter()
            .find(|w| w.pid == i64::from(pid) && w.layer == 0 && w.alpha > 0.0)
            .map(|w| w.bounds);
        if active != self.active_window {
            self.active_window = active;
            events.push(PlatformEvent::ActiveWindow(active));
        }
    }
}

impl Drop for MacBackend {
    fn drop(&mut self) {
        let _pool = Pool::new();
        self.unregister_hotkeys();
        let menus = MENUS.with(|menus| std::mem::take(&mut *menus.borrow_mut()));
        unsafe {
            if let Some(sound) = self.active_sound.take() {
                msg!(sound, c"stop"; bool);
                msg!(sound, c"release"; ());
            }
            if let Some(item) = self.status.take() {
                let bar: Id = msg!(class(c"NSStatusBar"), c"systemStatusBar"; Id);
                msg!(bar, c"removeStatusItem:", item => Id; ());
                msg!(item, c"release"; ());
            }
            if let Some(menu) = menus.pet {
                msg!(menu, c"release"; ());
            }
            drop(std::mem::take(&mut self.preferences));
            msg!(self.menu_target, c"release"; ());
            if !self.hotkey_handler.is_null() {
                RemoveEventHandler(self.hotkey_handler);
            }
            let local: Id = msg!(class(c"NSNotificationCenter"), c"defaultCenter"; Id);
            let shared: Id = msg!(workspace(), c"notificationCenter"; Id);
            msg!(local, c"removeObserver:", self.observer => Id; ());
            msg!(shared, c"removeObserver:", self.observer => Id; ());
            msg!(application(), c"setDelegate:", null_mut() => Id; ());
            msg!(self.observer, c"release"; ());
        }
    }
}

impl PlatformBackend for MacBackend {
    fn platform(&self) -> PlatformConvention {
        PlatformConvention::MacOs
    }

    fn supports_capture_exclusion(&self) -> bool {
        false
    }

    fn query_displays(&mut self) -> Vec<DisplayInfo> {
        let displays = displays_and_menu_bar(&raw_windows()).0;
        if !displays.is_empty() {
            self.displays = displays;
        }
        self.displays.clone()
    }

    fn query_windows(&mut self) -> Vec<WindowSnapshot> {
        let _pool = Pool::new();
        let raw = raw_windows();
        let (displays, _) = displays_and_menu_bar(&raw);
        snapshot_windows(raw, &displays)
    }

    fn query_single_window(&mut self, window_id: u64) -> Option<Rect> {
        window_bounds(window_id)
    }

    fn query_cursor_and_modifiers(&mut self) -> CursorSample {
        let _pool = Pool::new();
        unsafe {
            let location = msg!(class(c"NSEvent"), c"mouseLocation"; CgPoint);
            let since =
                CGEventSourceSecondsSinceLastEventType(SESSION_STATE_COMBINED, ANY_INPUT_EVENT);
            CursorSample {
                pos: Point::new(
                    location.x as f32,
                    (main_display_height() - location.y) as f32,
                ),
                primary_down: CGEventSourceButtonState(SESSION_STATE_COMBINED, MOUSE_BUTTON_LEFT),
                shift_down: CGEventSourceFlagsState(SESSION_STATE_COMBINED) & FLAG_MASK_SHIFT != 0,
                last_system_input_ms: (INPUT_CLOCK_BASE_MS
                    + self.clock.elapsed().as_millis() as u64)
                    .saturating_sub((since * 1000.0) as u64),
            }
        }
    }

    fn register_hotkeys(
        &mut self,
        summon: Option<&str>,
        hide: Option<&str>,
    ) -> HotkeyRegistrationResult {
        self.unregister_hotkeys();
        let installed = self.install_hotkey_handler();
        let mut conflicts = |text: Option<&str>, id| {
            text.is_some_and(|text| !installed || !self.register_hotkey(text, id))
        };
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
        let _pool = Pool::new();
        if focus {
            self.poll_hz = output.cursor_poll_hz;
        }
        let scale = self.scale_of(&output.display_id);
        let picture = &mut self.pictures[index];
        let Some(frame) = frame.filter(|_| output.visible) else {
            if focus {
                self.input.hide();
            }
            picture.picture.hide();
            picture.gate.reset();
            return;
        };

        let side = raster_side(frame.size_px, scale);
        let mut rect = picture_rect(output.position, frame.size_px);
        let subpixel = output.action.is_stride_locked()
            || output.hold.is_some()
            || output.action.is_movement()
            || output.blend.is_some();
        let offset = if subpixel {
            let (origin, offset) = snap_picture(Point::new(rect.x, rect.y), scale);
            rect.x = origin.x;
            rect.y = origin.y;
            offset
        } else {
            [0.0; 2]
        };
        if picture.gate.admit_at(output, frame, side, offset) {
            let drawn = if index == 0 {
                if let Some(pack) = &self.sprite_pack {
                    picture.draw_rgba(pack.rasterize(output, side, offset), scale)
                } else {
                    picture.draw(frame, side, scale, offset)
                }
            } else {
                picture.draw(frame, side, scale, offset)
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
            self.input.place(hit);
            unsafe {
                msg!(self.input.window, c"setIgnoresMouseEvents:", false => bool; ());
            }
            self.input.show();
        } else {
            unsafe {
                msg!(self.input.window, c"setIgnoresMouseEvents:", true => bool; ());
            }
            self.input.hide();
        }
    }

    fn set_capture_exclusion(&mut self, _enabled: bool) {}

    fn show_hint(&mut self, hint: Option<crate::guide::Hint>) {
        let Some(hint) = hint else {
            self.hint = None;
            return;
        };
        let _pool = Pool::new();
        unsafe {
            if self.hint.is_none() {
                let Ok(mut panel) = Panel::new(true) else {
                    return;
                };
                panel.place(hint.rect);
                let Some(empty) = string("") else { return };
                let field = msg!(class(c"NSTextField"), c"labelWithString:", empty.0 => CfRef; Id);
                msg!(field, c"setAlignment:", 1 => isize; ());
                let view = msg!(panel.window, c"contentView"; Id);
                msg!(view, c"setWantsLayer:", true => bool; ());
                let layer = msg!(view, c"layer"; Id);
                let color = msg!(class(c"NSColor"), c"windowBackgroundColor"; Id);
                msg!(layer, c"setBackgroundColor:", msg!(color, c"CGColor"; Id) => Id; ());
                msg!(layer, c"setCornerRadius:", 14.0 => f64; ());
                msg!(panel.window, c"setHasShadow:", true => bool; ());
                msg!(view, c"addSubview:", field => Id; ());
                self.hint = Some((panel, field, ""));
            }
            if let Some((panel, field, previous)) = &mut self.hint {
                if *previous != hint.text {
                    let Some(title) = string(hint.text) else {
                        return;
                    };
                    msg!(*field, c"setStringValue:", title.0 => CfRef; ());
                    *previous = hint.text;
                }
                if panel.frame.map(|r| r.width) != Some(hint.rect.width) || !panel.shown {
                    let frame = CgRect {
                        origin: CgPoint { x: 6.0, y: 8.0 },
                        size: CgSize {
                            width: f64::from(hint.rect.width) - 12.0,
                            height: 20.0,
                        },
                    };
                    msg!(*field, c"setFrame:", frame => CgRect; ());
                }
                panel.place(hint.rect);
                panel.show();
            }
        }
    }

    fn invalidate_surface(&mut self) {
        for picture in &mut self.pictures {
            picture.gate.reset();
            picture.picture.refresh();
        }
        self.input.refresh();
        if let Some(hint) = &mut self.hint {
            hint.0.refresh();
        }
    }

    fn open_settings_window(&mut self) {
        self.preferences.requested = true;
    }

    fn settings_active(&self) -> bool {
        self.preferences.active()
    }

    fn sync_settings(&mut self, form: crate::settings::SettingsForm) {
        if self.preferences.sync(form, self.menu_target) {
            self.settings_requests += 1;
        }
    }

    fn drain_platform_events(&mut self) -> Vec<PlatformEvent> {
        self.preferences.collect_closed();
        let _pool = Pool::new();
        let signals = SIGNALS.with(|signals| std::mem::take(&mut *signals.borrow_mut()));
        let mut events = signals.events;
        if signals.environment_changed {
            self.environment = None;
        }
        if signals.screens_changed {
            let displays = self.query_displays();
            if displays != self.announced {
                self.announced = displays;
                events.push(PlatformEvent::DisplaysChanged);
            }
        }
        self.watch_desktop(signals.front_changed, &mut events);
        events
    }

    fn query_environment(&mut self) -> PlatformEnvironment {
        if let Some((at, environment)) = self.environment {
            if at.elapsed() < ENVIRONMENT_TTL {
                return environment;
            }
        }
        let _pool = Pool::new();
        let environment = unsafe {
            let on_battery = Owned::new(IOPSCopyPowerSourcesInfo()).is_some_and(|snapshot| {
                text(IOPSGetProvidingPowerSourceType(snapshot.0)) == "Battery Power"
            });
            let process_info: Id = msg!(class(c"NSProcessInfo"), c"processInfo"; Id);
            let power_saver =
                !process_info.is_null() && msg!(process_info, c"isLowPowerModeEnabled"; bool);
            PlatformEnvironment {
                on_battery,
                power_saver,
                reduced_motion: msg!(
                    workspace(),
                    c"accessibilityDisplayShouldReduceMotion";
                    bool
                ),
            }
        };
        self.environment = Some((Instant::now(), environment));
        environment
    }

    fn sync_menus(&mut self, tray: &[MenuItem], pet_context: &[MenuItem]) {
        let _pool = Pool::new();
        let mut commands = MenuCommands::default();
        let mut sink = NativeMenus {
            target: self.menu_target,
        };
        let tray = build_menu(&mut sink, tray, &mut commands);
        let pet = build_menu(&mut sink, pet_context, &mut commands);
        let previous = MENUS.with(|menus| {
            std::mem::replace(
                &mut *menus.borrow_mut(),
                Menus {
                    pet: Some(pet),
                    commands,
                },
            )
        });
        unsafe {
            if let Some(menu) = previous.pet {
                msg!(menu, c"release"; ());
            }
            let item = *self.status.get_or_insert_with(|| status_item());
            msg!(item, c"setMenu:", tray => Id; ());
            msg!(tray, c"release"; ());
        }
    }

    fn play_sound(&mut self, cue: pet_core::SoundCue) {
        let _pool = Pool::new();
        let wav = self
            .sound_cache
            .entry(cue)
            .or_insert_with(|| pet_render::synthesize_wav(cue));
        unsafe {
            if let Some(previous) = self.active_sound.take() {
                msg!(previous, c"stop"; bool);
                msg!(previous, c"release"; ());
            }
            let data = CFDataCreate(null(), wav.as_ptr(), wav.len() as isize);
            if data.is_null() {
                return;
            }
            let sound: Id = msg!(
                msg!(class(c"NSSound"), c"alloc"; Id),
                c"initWithData:",
                data => CfRef;
                Id
            );
            CFRelease(data);
            if !sound.is_null() {
                msg!(sound, c"play"; bool);
                self.active_sound = Some(sound);
            }
        }
    }

    fn apply_toy(&mut self, toy: Option<&pet_core::ToyState>) {
        let _pool = Pool::new();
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
            self.toy_picture = Some(picture);
        }
        let scale = self
            .displays
            .iter()
            .find(|d| d.frame.contains(toy.position))
            .or_else(|| self.displays.iter().find(|d| d.is_primary))
            .map_or(1.0, |d| d.scale_factor);
        let frame = pet_render::build_toy_frame(toy);
        let side = raster_side(frame.size_px, scale);
        let rect = toy.bounds();
        if let Some(picture) = self.toy_picture.as_mut() {
            if picture.draw(&frame, side, scale, [0.0; 2]) {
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
        let _pool = Pool::new();
        unsafe {
            let panel: Id = msg!(class(c"NSOpenPanel"), c"openPanel"; Id);
            if panel.is_null() {
                return None;
            }
            msg!(panel, c"setCanChooseFiles:", false => bool; ());
            msg!(panel, c"setCanChooseDirectories:", true => bool; ());
            msg!(panel, c"setAllowsMultipleSelection:", false => bool; ());
            msg!(application(), c"activateIgnoringOtherApps:", true => bool; ());
            let response = msg!(panel, c"runModal"; isize);
            if response != 1 {
                return None;
            }
            let url: Id = msg!(panel, c"URL"; Id);
            if url.is_null() {
                return None;
            }
            let path: CfRef = msg!(url, c"path"; CfRef);
            let value = text(path);
            (!value.is_empty()).then_some(value)
        }
    }

    fn query_launch_at_login(&self) -> crate::launch_login::LaunchAtLoginState {
        crate::launch_login::query_system_state()
    }

    fn set_launch_at_login(&mut self, enabled: bool) -> Result<bool, String> {
        crate::launch_login::set_system_state(enabled)
    }
}

impl NativeShell for MacBackend {
    const NAME: &'static str = "macos";

    fn waker(&self) -> Box<dyn Fn() + Send> {
        Box::new(|| unsafe { post_wake() })
    }

    fn wait(&mut self, timeout: Option<Duration>) {
        let _pool = Pool::new();
        unsafe {
            let dates = class(c"NSDate");
            let mut until: Id = match timeout {
                Some(timeout) => msg!(
                    dates,
                    c"dateWithTimeIntervalSinceNow:",
                    timeout.as_secs_f64() => f64;
                    Id
                ),
                None => msg!(dates, c"distantFuture"; Id),
            };
            let app = application();
            loop {
                let event: Id = msg!(
                    app,
                    c"nextEventMatchingMask:untilDate:inMode:dequeue:",
                    EVENT_MASK_ANY => usize,
                    until => Id,
                    kCFRunLoopDefaultMode => CfRef,
                    true => bool;
                    Id
                );
                if event.is_null() {
                    break;
                }
                // AppKit reports its own panel updates while we move. Dispatch
                // those too, but keep the frame deadline unless input arrived.
                let panel_update = timeout
                    .is_some_and(|d| d <= Duration::from_millis(pet_core::FRAME_MS))
                    && msg!(event, c"type"; usize) == EVENT_APPKIT_DEFINED;
                msg!(app, c"sendEvent:", event => Id; ());
                if !panel_update {
                    until = msg!(dates, c"distantPast"; Id);
                }
            }
        }
    }

    fn utc_offset_minutes(&self) -> i32 {
        unsafe {
            Owned::new(CFTimeZoneCopySystem()).map_or(0, |zone| {
                (CFTimeZoneGetSecondsFromGMT(zone.0, CFAbsoluteTimeGetCurrent()) / 60.0) as i32
            })
        }
    }

    fn cursor_poll_hz(&self) -> u16 {
        self.poll_hz
    }

    fn max_refresh_hz(&self) -> f32 {
        self.displays
            .iter()
            .map(|d| d.refresh_hz)
            .fold(60.0_f32, f32::max)
    }

    fn next_check_in(&self) -> Option<Duration> {
        self.fullscreen
            .next
            .map(|at| at.saturating_duration_since(Instant::now()))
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
        let pet = MENUS.with(|menus| menus.borrow().pet);
        unsafe {
            let tray: Option<Id> = self.status.map(|item| msg!(item, c"menu"; Id));
            [tray, pet]
                .into_iter()
                .flatten()
                .map(|menu| msg!(menu, c"numberOfItems"; isize) as u64)
                .sum()
        }
    }
}

mod preferences;
