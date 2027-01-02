use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null_mut, NonNull};

use pet_core::{
    DisplayInfo, FocusCommand, FocusStatus, FullscreenSignal, GrabZone, InputEvent, PerchSurface,
    PetCommand, PetConfig, PetGroup, PetInput, Point, Rect, StepOutput, ToyState,
    TrackedWindowEvent, WindowSnapshot, WindowsFullscreenSignal,
};
use pet_render::{
    build_frame_with_look, frame_number_for, preflight_pack, PackReport, PetAppearance, PetLook,
    PetVisualFrame,
};
use serde::{Deserialize, Serialize};

const ABI_VERSION: u32 = 1;
const MIN_SIZE_PX: f32 = 16.0;
const MAX_SIZE_PX: f32 = 2048.0;
const OK: i32 = 0;
const ERR_ARGUMENT: i32 = -1;
const ERR_PANIC: i32 = -2;

pub struct D2pHandle {
    engine: PetGroup,
    friends: Vec<PetLook>,
    displays: Vec<DisplayInfo>,
    look: Option<PetLook>,
    appearance: PetAppearance,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Fullscreen {
    Native(bool),
    WindowsAppBar(bool),
    WindowsNotificationState(i32),
    Borderless {
        windows: Vec<WindowSnapshot>,
        menu_bar_visible: bool,
    },
    SingleWindow {
        window_id: u64,
        bounds: Option<Rect>,
    },
}

impl From<Fullscreen> for FullscreenSignal {
    fn from(signal: Fullscreen) -> Self {
        match signal {
            Fullscreen::Native(active) => Self::Native(active),
            Fullscreen::WindowsAppBar(active) => {
                Self::Windows(WindowsFullscreenSignal::AppBarFullscreen(active))
            }
            Fullscreen::WindowsNotificationState(state) => {
                Self::Windows(WindowsFullscreenSignal::NotificationState(state))
            }
            Fullscreen::Borderless {
                windows,
                menu_bar_visible,
            } => Self::Borderless {
                windows,
                menu_bar_visible,
            },
            Fullscreen::SingleWindow { window_id, bounds } => {
                Self::SingleWindow { window_id, bounds }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct Input {
    now_ms: u64,
    local_hour: u8,
    cursor: Point,
    cursor_idle_ms: Option<u64>,
    primary_down: bool,
    shift_down: bool,
    input_lost: bool,
    events: Vec<InputEvent>,
    windows: Option<Vec<WindowSnapshot>>,
    desktop_icons: Vec<Rect>,
    window_events: Vec<TrackedWindowEvent>,
    targeted_window_events: Vec<(u64, TrackedWindowEvent)>,
    active_window: Option<Rect>,
    pointed_box: Option<Rect>,
    fullscreen: Option<Fullscreen>,
    displays_changed: Option<Vec<DisplayInfo>>,
    resumed_from_sleep: bool,
    summon: bool,
    hide: bool,
    commands: Vec<PetCommand>,
    together: Option<pet_core::Together>,
    focus_command: Option<FocusCommand>,
    toss_toy: Option<Point>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            now_ms: 0,
            local_hour: 12,
            cursor: Point::default(),
            cursor_idle_ms: None,
            primary_down: false,
            shift_down: false,
            input_lost: false,
            events: Vec::new(),
            windows: None,
            desktop_icons: Vec::new(),
            window_events: Vec::new(),
            targeted_window_events: Vec::new(),
            active_window: None,
            pointed_box: None,
            fullscreen: None,
            displays_changed: None,
            resumed_from_sleep: false,
            summon: false,
            hide: false,
            commands: Vec::new(),
            together: None,
            focus_command: None,
            toss_toy: None,
        }
    }
}

impl From<Input> for PetInput {
    fn from(input: Input) -> Self {
        Self {
            now_ms: input.now_ms,
            local_hour: input.local_hour,
            cursor: input.cursor,
            cursor_idle_ms: input.cursor_idle_ms,
            primary_down: input.primary_down,
            shift_down: input.shift_down,
            input_lost: input.input_lost,
            events: input.events,
            windows: input.windows,
            desktop_icons: input.desktop_icons,
            window_events: input.window_events,
            targeted_window_events: input.targeted_window_events,
            active_window: input.active_window,
            pointed_box: input.pointed_box,
            fullscreen: input.fullscreen.map(FullscreenSignal::from),
            displays_changed: input.displays_changed,
            resumed_from_sleep: input.resumed_from_sleep,
            summon: input.summon,
            hide: input.hide,
            commands: input.commands,
        }
    }
}

#[derive(Serialize)]
struct Rendered<'a> {
    step: StepOutput,
    frame: PetVisualFrame,
    debug: Debug<'a>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    others: Vec<Companion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    focus: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    focus_timer: Option<FocusStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    toy: Option<ToyState>,
}

#[derive(Serialize)]
struct Companion {
    step: StepOutput,
    frame: PetVisualFrame,
}

#[derive(Serialize)]
struct Debug<'a> {
    grab_zone: Option<GrabZone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    support: Option<Point>,
    surfaces: &'a [PerchSurface],
    #[serde(skip_serializing_if = "Option::is_none")]
    inspection: Option<(Point, f32)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    watched_windows: Vec<u64>,
    sprite_frame: u8,
}

#[derive(Serialize)]
struct Failure<'a> {
    error: &'a str,
}

unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() || len > isize::MAX as usize {
        None
    } else {
        Some(std::slice::from_raw_parts(ptr, len))
    }
}

#[derive(Default, Deserialize)]
struct RenderConfig {
    #[serde(flatten)]
    pet: PetConfig,
    #[serde(default)]
    friends: Vec<PetLook>,
    look: Option<PetLook>,
}

fn new_group(
    seed: u64,
    config: PetConfig,
    displays: Vec<DisplayInfo>,
    friends: &[PetLook],
) -> PetGroup {
    let mut group = PetGroup::new(seed, config, displays);
    for look in friends {
        group.add(look.species());
    }
    group
}

fn parse_config(json: &[u8]) -> Option<RenderConfig> {
    if json.is_empty() {
        return Some(RenderConfig::default());
    }
    let mut config: RenderConfig = serde_json::from_slice(json).ok()?;
    if config.friends.len() >= pet_core::MAX_PETS {
        return None;
    }
    if let Some(look) = config.look {
        config.pet.species = look.species();
    }
    (MIN_SIZE_PX..=MAX_SIZE_PX)
        .contains(&config.pet.size_px)
        .then_some(config)
}

fn render(handle: &mut D2pHandle, json: &[u8]) -> Result<Vec<u8>, String> {
    let input: Input = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    if let Some(kind) = input.together {
        handle.engine.gather(kind);
    }
    if let Some(cmd) = input.focus_command {
        handle.engine.apply_focus_command(cmd);
    }
    if let Some(origin) = input.toss_toy {
        handle.engine.toss_toy(Some(origin));
    }
    let group = handle.engine.step(&input.into());
    let pets = handle.engine.pets();
    let mut all: Vec<_> = group
        .pets
        .into_iter()
        .enumerate()
        .map(|(i, step)| {
            let look = if i == 0 {
                handle.look
            } else {
                Some(handle.friends[i - 1])
            };
            let frame = build_frame_with_look(&step, pets[i].config(), &handle.appearance, look);
            Companion { step, frame }
        })
        .collect();
    let Companion { step, frame } = all.remove(group.focus);
    let current = &pets[group.focus];
    let watched_windows = handle.engine.watched_windows();
    let debug = Debug {
        grab_zone: current.held_zone(),
        surfaces: current.surfaces(),
        inspection: pets.iter().find_map(|pet| pet.inspection()),
        support: pets.iter().find_map(|pet| pet.support_point()),
        contact: match step.overlay.variation {
            pet_core::MotionVariant::Push => Some("push"),
            pet_core::MotionVariant::Traverse => Some("traverse"),
            _ => None,
        },
        watched_windows,
        sprite_frame: frame_number_for(
            step.action,
            step.phase,
            step.stride_phase,
            step.overlay.variation,
        ) as u8,
    };
    let focus = (!all.is_empty()).then_some(group.focus);
    serde_json::to_vec(&Rendered {
        step,
        frame,
        debug,
        others: all,
        focus,
        focus_timer: group.focus_timer,
        toy: group.toy,
    })
    .map_err(|e| e.to_string())
}

fn failure(error: &str) -> Vec<u8> {
    serde_json::to_vec(&Failure { error }).unwrap_or_default()
}

fn into_raw(buffer: Vec<u8>) -> (*mut u8, usize) {
    let len = buffer.len();
    (Box::into_raw(buffer.into_boxed_slice()).cast(), len)
}

#[no_mangle]
pub extern "C" fn d2p_abi_version() -> u32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn d2p_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return NonNull::dangling().as_ptr();
    }
    let mut buffer = Vec::new();
    if buffer.try_reserve_exact(len).is_err() {
        return null_mut();
    }
    buffer.resize(len, 0);
    into_raw(buffer).0
}

/// # Safety
/// `ptr` and `len` must come from one `d2p_alloc` call and must not be freed twice.
#[no_mangle]
pub unsafe extern "C" fn d2p_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len != 0 {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

/// # Safety
/// `ptr` and `len` must come from one `d2p_engine_step_and_render_json` call.
#[no_mangle]
pub unsafe extern "C" fn d2p_buffer_free(ptr: *mut u8, len: usize) {
    d2p_dealloc(ptr, len);
}

/// # Safety
/// Each pointer must be readable for its length.
#[no_mangle]
pub unsafe extern "C" fn d2p_engine_new(
    seed: u64,
    config_json_ptr: *const u8,
    config_json_len: usize,
    displays_json_ptr: *const u8,
    displays_json_len: usize,
) -> *mut D2pHandle {
    let (Some(config), Some(displays)) = (
        bytes(config_json_ptr, config_json_len),
        bytes(displays_json_ptr, displays_json_len),
    ) else {
        return null_mut();
    };
    catch_unwind(|| {
        let config = parse_config(config)?;
        let displays: Vec<DisplayInfo> = if displays.is_empty() {
            Vec::new()
        } else {
            serde_json::from_slice(displays).ok()?
        };
        Some(Box::into_raw(Box::new(D2pHandle {
            engine: new_group(seed, config.pet, displays.clone(), &config.friends),
            friends: config.friends,
            look: config.look,
            displays,
            appearance: PetAppearance::default(),
        })))
    })
    .ok()
    .flatten()
    .unwrap_or(null_mut())
}

#[derive(Deserialize)]
struct PackInspectEntry {
    name: String,
    #[serde(default)]
    header: Vec<u8>,
}

#[derive(Deserialize)]
struct PackInspectRequest {
    entries: Vec<PackInspectEntry>,
}

#[derive(Serialize)]
struct PackInspectResponse {
    report: PackReport,
}

/// # Safety
/// Input pointer must be readable for `input_json_len` bytes and `out_len` must be writable.
#[no_mangle]
pub unsafe extern "C" fn d2p_pack_validate_json(
    input_json_ptr: *const u8,
    input_json_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if out_len.is_null() {
        return null_mut();
    }
    let output = match bytes(input_json_ptr, input_json_len) {
        Some(raw) => catch_unwind(AssertUnwindSafe(|| {
            let req: PackInspectRequest = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
            let pairs: Vec<(&str, &[u8])> = req
                .entries
                .iter()
                .map(|e| (e.name.as_str(), e.header.as_slice()))
                .collect();
            let (report, _) = preflight_pack(&pairs);
            serde_json::to_vec(&PackInspectResponse { report }).map_err(|e| e.to_string())
        }))
        .unwrap_or_else(|_| Err("internal panic".to_string()))
        .unwrap_or_else(|error| failure(&error)),
        None => failure("invalid argument"),
    };
    let (ptr, len) = into_raw(output);
    out_len.write_unaligned(len);
    ptr
}

/// # Safety
/// `handle` must be null or a live handle from `d2p_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn d2p_engine_free(handle: *mut D2pHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

/// # Safety
/// `handle` must be null or live, the input readable for its length and `out_len` writable.
#[no_mangle]
pub unsafe extern "C" fn d2p_engine_step_and_render_json(
    handle: *mut D2pHandle,
    input_json_ptr: *const u8,
    input_json_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if out_len.is_null() {
        return null_mut();
    }
    let output = match (handle.as_mut(), bytes(input_json_ptr, input_json_len)) {
        (Some(handle), Some(input)) => catch_unwind(AssertUnwindSafe(|| render(handle, input)))
            .unwrap_or_else(|_| Err("internal panic".to_string()))
            .unwrap_or_else(|error| failure(&error)),
        _ => failure("invalid argument"),
    };
    let (ptr, len) = into_raw(output);
    out_len.write_unaligned(len);
    ptr
}

/// # Safety
/// `handle` must be null or live and the JSON readable for its length.
#[no_mangle]
pub unsafe extern "C" fn d2p_engine_update_config_json(
    handle: *mut D2pHandle,
    config_json_ptr: *const u8,
    config_json_len: usize,
) -> i32 {
    let (Some(handle), Some(json)) = (handle.as_mut(), bytes(config_json_ptr, config_json_len))
    else {
        return ERR_ARGUMENT;
    };
    catch_unwind(AssertUnwindSafe(|| match parse_config(json) {
        Some(config) => {
            let removed_idx = (config.friends.len() + 1 == handle.friends.len()).then(|| {
                (0..handle.friends.len()).find(|&idx| {
                    handle.friends[..idx] == config.friends[..idx]
                        && handle.friends[idx + 1..] == config.friends[idx..]
                })
            });
            if let Some(Some(idx)) = removed_idx {
                handle.engine.remove_at(idx + 1);
                handle.engine.set_config(config.pet);
            } else {
                let shared = handle
                    .friends
                    .iter()
                    .zip(&config.friends)
                    .take_while(|(a, b)| a == b)
                    .count();
                for _ in shared..handle.friends.len() {
                    handle.engine.remove_last();
                }
                handle.engine.set_config(config.pet);
                for look in &config.friends[shared..] {
                    handle.engine.add(look.species());
                }
            }
            handle.friends = config.friends;
            handle.look = config.look;
            OK
        }
        None => ERR_ARGUMENT,
    }))
    .unwrap_or(ERR_PANIC)
}

/// # Safety
/// `handle` must be null or a live handle from `d2p_engine_new`.
#[no_mangle]
pub unsafe extern "C" fn d2p_engine_reset(handle: *mut D2pHandle, seed: u64) -> i32 {
    let Some(handle) = handle.as_mut() else {
        return ERR_ARGUMENT;
    };
    catch_unwind(AssertUnwindSafe(|| {
        let config = handle.engine.config().clone();
        handle.engine = new_group(seed, config, handle.displays.clone(), &handle.friends);
        OK
    }))
    .unwrap_or(ERR_PANIC)
}
