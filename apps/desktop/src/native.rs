use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pet_core::{ActionKind, Facing, OverlayMicroMotion, PhysicalDisplay, Point, Rect, StepOutput};
use pet_render::PetVisualFrame;
use serde::Serialize;

use crate::backend::PlatformBackend;
use crate::host::{DesktopHost, HostClock, Startup};
use crate::instance::{AcquireResult, InstanceGuard, InstanceServer};
use crate::menu::MenuItem;
use crate::paths::AppPaths;

pub const GROUND_OFFSET: f32 = 0.07;
const CLOCK_BASE_MS: u64 = 1_000;
const MIN_WAIT: Duration = Duration::from_millis(1);
const WAKE_LIMIT: Duration = Duration::from_secs(3);
const RELAUNCH_DELAY: Duration = Duration::from_millis(100);

pub trait NativeShell: PlatformBackend {
    const NAME: &'static str;
    fn waker(&self) -> Box<dyn Fn() + Send>;
    fn wait(&mut self, timeout: Option<Duration>);
    fn utc_offset_minutes(&self) -> i32;
    fn cursor_poll_hz(&self) -> u16;
    fn max_refresh_hz(&self) -> f32 {
        60.0
    }
    fn next_check_in(&self) -> Option<Duration>;
    fn frames_rendered(&self) -> u64;
    fn visible_pictures(&self) -> usize {
        1
    }
    fn settings_requests(&self) -> u64;
    fn activate_pet_button(&self, _index: usize) -> bool {
        false
    }
    fn set_size_slider(&self, _px: u32) -> bool {
        false
    }
    fn menu_entries(&self) -> u64;
}

pub fn picture_rect(position: Point, size: f32) -> Rect {
    Rect::new(
        position.x - size / 2.0,
        position.y - size * (1.0 - GROUND_OFFSET),
        size,
        size,
    )
}

/// AppKit uses points for frame origins. Layered Win32 windows already
/// use physical pixels, so their origin is split with a unit scale.
pub fn snap_picture(origin: Point, scale: f32) -> (Point, [f32; 2]) {
    let snapped = Point::new(origin.x.round(), origin.y.round());
    let residual = [
        (origin.x - snapped.x) * scale,
        (origin.y - snapped.y) * scale,
    ];
    (snapped, residual)
}

pub fn hit_rect(position: Point, size: f32) -> Rect {
    Rect::new(position.x - size / 2.0, position.y - size, size, size)
}

pub fn sprite_hit_rect(position: Point, size: f32, opaque: Rect) -> Rect {
    let base = picture_rect(position, size);
    let pad = (size * 0.04).max(4.0);
    let w = (opaque.width * size + pad * 2.0).clamp(24.0, size);
    let h = (opaque.height * size + pad * 2.0).clamp(24.0, size);
    let x = (base.x + opaque.x * size - pad).clamp(base.x, base.right() - w);
    let y = (base.y + opaque.y * size - pad).clamp(base.y, base.bottom() - h);
    Rect::new(x, y, w, h)
}

pub fn raster_side(size_px: f32, scale: f32) -> u32 {
    (size_px * scale).round().max(1.0) as u32
}

pub fn premultiply(rgba: &[u8], blue_first: bool) -> Vec<u8> {
    convert_pixels(rgba.to_vec(), blue_first)
}

pub(crate) fn convert_pixels(mut rgba: Vec<u8>, blue_first: bool) -> Vec<u8> {
    rgba.truncate(rgba.len() / 4 * 4);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let scaled = |channel: u8| ((u16::from(channel) * u16::from(a) + 127) / 255) as u8;
        let (first, last) = if blue_first { (b, r) } else { (r, b) };
        *pixel = [scaled(first), scaled(g), scaled(last), a];
    }
    rgba
}

pub fn logical_to_physical(point: Point, physical: &[PhysicalDisplay], logical: &[Rect]) -> Point {
    physical
        .iter()
        .zip(logical)
        .min_by(|(_, a), (_, b)| {
            let gap = |frame: &Rect| point.distance_to(frame.nearest_point(point));
            gap(a)
                .total_cmp(&gap(b))
                .then(b.contains(point).cmp(&a.contains(point)))
        })
        .map_or(point, |(display, frame)| {
            Point::new(
                display.frame.x + (point.x - frame.x) * display.scale_factor,
                display.frame.y + (point.y - frame.y) * display.scale_factor,
            )
        })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RestPose {
    action: ActionKind,
    facing: Facing,
    overlay: OverlayMicroMotion,
    size_px: f32,
}

impl RestPose {
    pub fn of(output: &StepOutput, size_px: f32) -> Option<Self> {
        (output.action.is_rest()
            && output.blend.is_none()
            && !output.overlay.active
            && output.hold.is_none())
        .then_some(Self {
            action: output.action,
            facing: output.facing,
            overlay: output.overlay,
            size_px,
        })
    }
}

#[derive(Debug, PartialEq)]
enum Drawn {
    Still(RestPose, [f32; 2]),
    Moving(PetVisualFrame, [f32; 2]),
}

#[derive(Debug, Default)]
pub struct RenderGate {
    last: Option<(Drawn, u32)>,
}

impl RenderGate {
    pub fn admit(&mut self, output: &StepOutput, frame: &PetVisualFrame, side: u32) -> bool {
        self.admit_at(output, frame, side, [0.0; 2])
    }

    pub fn admit_at(
        &mut self,
        output: &StepOutput,
        frame: &PetVisualFrame,
        side: u32,
        offset: [f32; 2],
    ) -> bool {
        let next = if let Some(pose) = RestPose::of(output, frame.size_px) {
            Drawn::Still(pose, offset)
        } else {
            if matches!(&self.last, Some((Drawn::Moving(last, delta), previous)) if *previous == side && *delta == offset && last == frame)
            {
                return false;
            }
            Drawn::Moving(frame.clone(), offset)
        };
        let next = Some((next, side));
        if self.last == next {
            return false;
        }
        self.last = next;
        true
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

pub fn wait_timeout(
    now_ms: u64,
    next_wake_ms: Option<u64>,
    cursor_poll_hz: u16,
    check_in: Option<Duration>,
    remaining: Option<Duration>,
) -> Option<Duration> {
    let wake = next_wake_ms.map(|at| Duration::from_millis(at.saturating_sub(now_ms)));
    let poll =
        (cursor_poll_hz > 0).then(|| Duration::from_millis(1_000 / u64::from(cursor_poll_hz)));
    [wake, poll, check_in, remaining]
        .into_iter()
        .flatten()
        .min()
        .map(|timeout| timeout.max(MIN_WAIT))
}

pub fn menu_refresh_in(tray: &[MenuItem], now_unix_ms: u64) -> Option<Duration> {
    let returns_at = tray.iter().find_map(|item| item.return_at_unix_ms)?;
    let remaining = returns_at.saturating_sub(now_unix_ms);
    Some(Duration::from_millis(
        remaining.saturating_sub(1) % 60_000 + 1,
    ))
}

fn mono_ms(started: Instant) -> u64 {
    CLOCK_BASE_MS + started.elapsed().as_millis() as u64
}

fn clock<S: NativeShell>(shell: &S, started: Instant) -> HostClock {
    HostClock {
        mono_ms: mono_ms(started),
        unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as u64),
        utc_offset_minutes: shell.utc_offset_minutes(),
    }
}

type Opened<S> = (Box<DesktopHost<S>>, Arc<AtomicBool>);

fn open<S: NativeShell>(
    shell: S,
    paths: AppPaths,
    server: InstanceServer,
    launched_automatically: bool,
    started: Instant,
) -> Result<Opened<S>, String> {
    let signaled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&signaled);
    let wake = shell.waker();
    server.set_waker(Box::new(move || {
        flag.store(true, Ordering::SeqCst);
        wake();
    }));
    let now = clock(&shell, started);
    match DesktopHost::start(paths, shell, Some(server), launched_automatically, now) {
        Startup::Running(host) => Ok((host, signaled)),
        Startup::CrashLoopStopped => Err("stopped after repeated crashes".to_string()),
    }
}

#[derive(Default)]
struct FramePacer {
    deadline: Option<Instant>,
}

impl FramePacer {
    fn timeout(
        &mut self,
        start: Instant,
        end: Instant,
        animating: bool,
        period: Duration,
        timeout: Option<Duration>,
    ) -> Option<Duration> {
        if !animating {
            self.deadline = None;
            return timeout;
        }
        // A late OS wake must not permanently shift the cadence. Discard
        // long stalls instead of submitting a burst of catch-up frames.
        let base = self
            .deadline
            .filter(|due| *due <= start && start.duration_since(*due) <= period / 4)
            .unwrap_or(start);
        let due = base + period;
        self.deadline = Some(due);
        let frame = due.saturating_duration_since(end).max(MIN_WAIT);
        Some(timeout.map_or(frame, |wait| wait.min(frame)))
    }
}

fn frame_period(uncapped_high_refresh: bool, on_battery: bool, max_refresh_hz: f32) -> Duration {
    if uncapped_high_refresh && !on_battery && max_refresh_hz >= 100.0 {
        Duration::from_millis(8)
    } else {
        Duration::from_millis(pet_core::FRAME_MS)
    }
}

fn drive<S: NativeShell>(
    host: &mut DesktopHost<S>,
    started: Instant,
    limit: Option<Duration>,
) -> u64 {
    let mut wakes = 0;
    let mut menus = None;
    let mut countdown = None;
    let mut pacer = FramePacer::default();
    loop {
        let start = Instant::now();
        let now = clock(host.backend(), started);
        let tick = host.tick(now);
        wakes += 1;
        let remaining = limit.map(|limit| limit.saturating_sub(started.elapsed()));
        if tick.quit || remaining == Some(Duration::ZERO) {
            return wakes;
        }
        let next = (
            host.settings()
                .timed_hide_until_unix_ms
                .filter(|at| *at != crate::store::HIDE_UNTIL_SUMMONED)
                .map(|at| {
                    (
                        at.saturating_sub(now.unix_ms).div_ceil(60_000),
                        now.utc_offset_minutes,
                    )
                }),
            host.focus_status()
                .map(|f| (f.remaining_ms.div_ceil(60_000), f.paused)),
        );
        if host.take_menu_update() || countdown != Some(next) || menus.is_none() {
            let current = (host.tray_menu(now), host.context_menu());
            if menus.as_ref() != Some(&current) {
                host.backend_mut().sync_menus(&current.0, &current.1);
            }
            countdown = Some(next);
            menus = Some(current);
        }
        let refresh = menus
            .as_ref()
            .and_then(|(tray, _)| menu_refresh_in(tray, now.unix_ms));
        let shell = host.backend();
        let check_in = if host.settings().timed_hide_until_unix_ms.is_some() {
            None
        } else {
            shell.next_check_in()
        };
        let timeout = wait_timeout(
            mono_ms(started),
            tick.next_wake_ms,
            shell.cursor_poll_hz(),
            check_in.into_iter().chain(refresh).min(),
            remaining,
        );
        let period = frame_period(
            host.settings().uncapped_high_refresh,
            host.engine_config().is_power_saving(),
            shell.max_refresh_hz(),
        );
        let animating = tick.visible
            && tick
                .next_wake_ms
                .is_some_and(|at| at <= now.mono_ms + pet_core::FRAME_MS);
        let timeout = pacer.timeout(start, Instant::now(), animating, period, timeout);
        host.backend_mut().wait(timeout);
    }
}

fn acquire(dir: &Path) -> Result<AcquireResult, String> {
    InstanceGuard::acquire(dir).map_err(|error| error.to_string())
}

pub fn run<S: NativeShell>(
    create: impl FnOnce() -> Result<S, String>,
    paths: AppPaths,
) -> Result<(), String> {
    run_with_mode(create, paths, false)
}

pub fn run_with_mode<S: NativeShell>(
    create: impl FnOnce() -> Result<S, String>,
    paths: AppPaths,
    launched_automatically: bool,
) -> Result<(), String> {
    let AcquireResult::Primary(server) = acquire(paths.dir())? else {
        println!("pet-desktop is already running; it has been asked to show the pet");
        return Ok(());
    };
    let started = Instant::now();
    let (mut host, _) = open(create()?, paths, server, launched_automatically, started)?;
    for notice in host.notices() {
        eprintln!("{}", notice.text);
    }
    drive(&mut host, started, None);
    host.shutdown().map_err(|error| error.to_string())
}

#[derive(Clone, Debug, Serialize)]
pub struct SmokeReport {
    pub status: &'static str,
    pub platform: &'static str,
    pub displays: usize,
    pub windows: usize,
    pub frames_rendered: u64,
    pub menu_items: u64,
    pub pet_buttons: usize,
    pub size_slider: bool,
    pub wakes: u64,
    pub elapsed_ms: u64,
}

fn relaunch_wakes<S: NativeShell>(
    host: &mut DesktopHost<S>,
    signaled: &AtomicBool,
    dir: PathBuf,
) -> Result<(), String> {
    let second = thread::spawn(move || {
        thread::sleep(RELAUNCH_DELAY);
        matches!(
            InstanceGuard::acquire(&dir),
            Ok(AcquireResult::SignaledExisting)
        )
    });
    let waiting = Instant::now();
    while !signaled.load(Ordering::SeqCst) && waiting.elapsed() < WAKE_LIMIT {
        host.backend_mut().wait(Some(WAKE_LIMIT));
    }
    let woke_in_time = waiting.elapsed() < WAKE_LIMIT;
    let delivered = second.join().unwrap_or(false);
    if delivered && woke_in_time {
        Ok(())
    } else {
        Err("a second launch did not wake the event loop".to_string())
    }
}

fn smoke_in<S: NativeShell>(
    create: impl FnOnce() -> Result<S, String>,
    dir: PathBuf,
    duration: Duration,
) -> Result<SmokeReport, String> {
    let AcquireResult::Primary(server) = acquire(&dir)? else {
        return Err("a fresh folder already had a running instance".to_string());
    };
    let started = Instant::now();
    let (mut host, signaled) = open(create()?, AppPaths::at(dir.clone()), server, false, started)?;
    relaunch_wakes(&mut host, &signaled, dir)?;
    let wakes = drive(&mut host, started, Some(duration));
    let mut pet_buttons = 0;
    let mut size_slider = false;
    if host.backend().settings_active() {
        for (index, look) in pet_render::PetLook::ALL.into_iter().enumerate().rev() {
            if !host.backend().activate_pet_button(index) {
                return Err(format!("missing pet button for {look:?}"));
            }
            host.tick(clock(host.backend(), started));
            if host.settings().look != Some(look) || host.engine_config().species != look.species()
            {
                return Err(format!("pet button did not select {look:?}"));
            }
            pet_buttons += 1;
        }
        for px in [
            crate::store::MIN_SLIDER_SIZE,
            137,
            crate::store::DEFAULT_PET_SIZE,
        ] {
            if !host.backend().set_size_slider(px) {
                return Err("missing pet size slider".into());
            }
            host.tick(clock(host.backend(), started));
            if host.engine_config().size_px != px as f32 {
                return Err(format!("slider did not resize the pet to {px} px"));
            }
        }
        size_slider = true;
    }
    use crate::backend::MenuAction;
    if host.backend().visible_pictures() == 0 {
        host.queue_menu(MenuAction::SummonPet);
        host.tick(clock(host.backend(), started));
    }
    let baseline = host.backend().frames_rendered();
    for look in pet_render::PetLook::ALL
        .into_iter()
        .skip(2)
        .take(pet_core::MAX_PETS - 1)
    {
        host.queue_menu(MenuAction::AddFriend(look));
    }
    host.tick(clock(host.backend(), started));
    if host.backend().visible_pictures() != pet_core::MAX_PETS
        || host.backend().frames_rendered() < baseline + (pet_core::MAX_PETS - 1) as u64
    {
        return Err("missing companion frames".into());
    }
    for _ in 1..pet_core::MAX_PETS {
        host.queue_menu(MenuAction::RemoveFriend);
    }
    host.tick(clock(host.backend(), started));
    if host.backend().visible_pictures() != 1 {
        return Err("companion panels still visible".into());
    }
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let displays = host.backend_mut().query_displays().len();
    let windows = host.backend_mut().query_windows().len();
    let frames_rendered = host.backend().frames_rendered();
    let summoned = host.backend().settings_requests() > 0;
    let menu_items = host.backend().menu_entries();
    host.shutdown().map_err(|error| error.to_string())?;
    if displays == 0 {
        return Err("no display was found".to_string());
    }
    if frames_rendered == 0 {
        return Err("no frame was drawn".to_string());
    }
    if menu_items == 0 {
        return Err("no native menu was built".to_string());
    }
    if !summoned {
        return Err("a second launch did not reach the host".to_string());
    }
    Ok(SmokeReport {
        status: "ok",
        platform: S::NAME,
        displays,
        windows,
        frames_rendered,
        menu_items,
        pet_buttons,
        size_slider,
        wakes,
        elapsed_ms,
    })
}

pub fn smoke<S: NativeShell>(
    create: impl FnOnce() -> Result<S, String>,
    duration: Duration,
) -> Result<SmokeReport, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "desk2pet-smoke-native-{}-{nanos}",
        std::process::id()
    ));
    let result = smoke_in(create, dir.clone(), duration);
    let removed = std::fs::remove_dir_all(&dir).map_err(|error| error.to_string());
    let report = result?;
    removed?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_frames_rejoin_the_clock_but_idle_input_and_stalls_reset_it() {
        let mut pacer = FramePacer::default();
        let base = Instant::now();
        let ms = Duration::from_millis;
        let period = Duration::from_millis(pet_core::FRAME_MS);
        let mut next = |start, cost, active, cap| {
            pacer.timeout(
                base + ms(start),
                base + ms(start + cost),
                active,
                period,
                cap,
            )
        };
        assert_eq!(next(0, 4, true, Some(ms(12))), Some(ms(12)));
        assert_eq!(next(18, 5, true, Some(ms(11))), Some(ms(9)));
        assert_eq!(next(36, 4, true, Some(ms(3))), Some(ms(3)));
        assert_eq!(next(41, 4, true, Some(ms(12))), Some(ms(12)));
        assert_eq!(next(59, 4, false, None), None);
        assert_eq!(next(60, 5, true, Some(ms(11))), Some(ms(11)));
        assert_eq!(next(112, 4, true, Some(ms(12))), Some(ms(12)));
        assert_eq!(next(129, 24, true, Some(ms(1))), Some(MIN_WAIT));
        assert_eq!(next(160, 0, false, Some(ms(7000))), Some(ms(7000)));
        assert_eq!(frame_period(true, false, 120.0), ms(8));
        assert_eq!(frame_period(true, true, 120.0), ms(16));
        assert_eq!(frame_period(true, false, 60.0), ms(16));
        assert_eq!(frame_period(false, false, 120.0), ms(16));
    }
}
