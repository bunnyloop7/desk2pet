use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::Path;
use std::sync::Arc;

use crate::native::RestPose;
use pet_core::{
    DisplayInfo, FullscreenSignal, InputEvent, PetCommand, PetConfig, PetGroup, PetInput,
    PlatformConvention, Point, Rect, ShellRequest, TrackedWindowEvent, WindowSnapshot, FRAME_MS,
};
use pet_render::{build_frame_with_look, PetAppearance, PetVisualFrame};

use crate::backend::{
    CursorSample, HotkeyId, MenuAction, PlatformBackend, PlatformEnvironment, PlatformEvent,
};
use crate::crash_guard::{CrashGuard, StartupDecision};
use crate::guide::{Guide, Hint};
use crate::i18n::{text, Message};
use crate::instance::{InstanceCommand, InstanceServer};
use crate::menu::{build_pet_context_menu, build_tray_menu, monitor_label, MenuItem};
use crate::paths::AppPaths;
use crate::store::{
    AppSettings, LoadOrigin, Locale, SettingsStore, HIDE_UNTIL_SUMMONED, MAX_SIZE_PX, MIN_SIZE_PX,
};

const WATCH_IDLE_MS: u64 = 500;
const WATCH_MOVING_MS: u64 = FRAME_MS;
const WATCH_SETTLE_MS: u64 = 500;
const INPUT_JITTER_MS: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostClock {
    pub mono_ms: u64,
    pub unix_ms: u64,
    pub utc_offset_minutes: i32,
}

impl HostClock {
    fn local_minute_of_day(&self, unix_ms: u64) -> u64 {
        let minutes = (unix_ms / 60_000) as i64 + i64::from(self.utc_offset_minutes);
        minutes.rem_euclid(1_440) as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostTick {
    pub next_wake_ms: Option<u64>,
    pub visible: bool,
    pub quit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    SummonShortcutConflict,
    HideShortcutConflict,
    CrashLoopStopped,
    SaveFailed,
    LaunchAtLoginUnavailable,
    SpritePackRights,
    SpritePackFailed,
}

impl NoticeKind {
    fn message(self) -> Message {
        match self {
            Self::SummonShortcutConflict => Message::SummonShortcutConflict,
            Self::HideShortcutConflict => Message::HideShortcutConflict,
            Self::CrashLoopStopped => Message::CrashLoopStopped,
            Self::SaveFailed => Message::SaveFailed,
            Self::LaunchAtLoginUnavailable => Message::LaunchAtLoginUnavailable,
            Self::SpritePackRights => Message::SpritePackRightsNotice,
            Self::SpritePackFailed => Message::SpritePackFailed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}

pub enum Startup<B: PlatformBackend> {
    Running(Box<DesktopHost<B>>),
    CrashLoopStopped,
}

struct Watch {
    id: u64,
    bounds: Rect,
    sampled_ms: u64,
    moving_until_ms: u64,
}

impl Watch {
    fn next_poll_ms(&self) -> u64 {
        let interval = if self.sampled_ms < self.moving_until_ms {
            WATCH_MOVING_MS
        } else {
            WATCH_IDLE_MS
        };
        self.sampled_ms.saturating_add(interval)
    }
}

struct FullscreenPoll {
    window_id: u64,
    interval_ms: u64,
    next_ms: u64,
}

fn engine_config(pet: &PetConfig, environment: PlatformEnvironment) -> PetConfig {
    PetConfig {
        on_battery: pet.on_battery || environment.on_battery,
        power_saver: pet.power_saver || environment.power_saver,
        reduced_motion: pet.reduced_motion || environment.reduced_motion,
        ..pet.clone()
    }
}

fn notice_text(locale: Locale, kind: NoticeKind, detail: &str) -> String {
    text(locale, kind.message())
        .replace("{shortcut}", detail)
        .replace("{reason}", detail)
}

#[derive(Default)]
struct Gathered {
    summon: bool,
    resumed: bool,
    input_lost: bool,
    displays_changed: bool,
    commands: Vec<PetCommand>,
    events: Vec<InputEvent>,
    window_events: Vec<TrackedWindowEvent>,
    targeted_window_events: Vec<(u64, TrackedWindowEvent)>,
    pointer: Option<Point>,
    button: Option<bool>,
}

pub struct DesktopHost<B: PlatformBackend> {
    backend: B,
    engine: PetGroup,
    appearance: PetAppearance,
    still: Vec<Option<(RestPose, PetVisualFrame)>>,
    friends: Vec<pet_render::PetLook>,
    sprite_pack: Option<Arc<pet_render::SpritePack>>,
    sprite_pack_error: String,
    menus_dirty: bool,
    store: SettingsStore,
    settings: AppSettings,
    environment: PlatformEnvironment,
    crash_guard: CrashGuard,
    instance: Option<InstanceServer>,
    notices: Vec<Notice>,
    summon_shortcut: Option<String>,
    hide_shortcut: Option<String>,
    guide: Guide,
    settings_dirty: bool,
    save_size_at: Option<u64>,
    suppress_onboarding: bool,
    suppress_settings_window: bool,
    startup_commands: Vec<PetCommand>,
    windows: Vec<WindowSnapshot>,
    windows_wanted: bool,
    watches: HashMap<u64, Watch>,
    primary_watch: Option<u64>,
    fullscreen_poll: Option<FullscreenPoll>,
    fullscreen_queue: VecDeque<FullscreenSignal>,
    active_window: Option<Rect>,
    last_cursor: Option<CursorSample>,
    last_input_ms: u64,
    displays: Vec<DisplayInfo>,
    pointer_held: bool,
    deferred: Vec<PlatformEvent>,
    visible: bool,
    quit: bool,
}

fn fresh_seed() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.finish().max(1)
}

impl<B: PlatformBackend> DesktopHost<B> {
    pub fn start(
        paths: AppPaths,
        mut backend: B,
        instance: Option<InstanceServer>,
        launched_automatically: bool,
        clock: HostClock,
    ) -> Startup<B> {
        let mut crash_guard = CrashGuard::new(paths.clone());
        let StartupDecision::Run {
            suppress_onboarding,
            suppress_settings_window,
            show_crash_loop_notice,
        } = crash_guard.on_startup(clock.unix_ms, launched_automatically)
        else {
            return Startup::CrashLoopStopped;
        };

        let platform = backend.platform();
        let store = SettingsStore::new(paths, platform);
        let (mut settings, origin) = store.load();
        let mut dirty = origin != LoadOrigin::Primary;
        if settings.pet_seed == 0 {
            settings.pet_seed = fresh_seed();
            dirty = true;
        }
        if settings
            .timed_hide_until_unix_ms
            .is_some_and(|until| until != HIDE_UNTIL_SUMMONED && clock.unix_ms >= until)
        {
            settings.timed_hide_until_unix_ms = None;
            dirty = true;
        }
        if show_crash_loop_notice {
            settings.notify_crash_stopped = true;
            dirty = true;
        }

        let registration = backend.register_hotkeys(
            settings.summon_shortcut.as_deref(),
            settings.hide_shortcut.as_deref(),
        );
        if backend.supports_capture_exclusion() && platform == PlatformConvention::Windows {
            backend.set_capture_exclusion(settings.exclude_from_capture);
        }
        let environment = backend.query_environment();
        let displays = backend.query_displays();
        let mut engine = PetGroup::new(
            settings.pet_seed,
            engine_config(&settings.pet, environment),
            displays.clone(),
        );
        let mut friends = Vec::new();
        for &look in settings
            .friends
            .iter()
            .take(pet_core::MAX_PETS.saturating_sub(1))
        {
            if backend.resize_group(friends.len() + 2) && engine.add(look.species()) {
                friends.push(look);
            }
        }
        let still = vec![None; friends.len() + 1];
        let startup_commands = settings
            .timed_hide_until_unix_ms
            .map(|_| PetCommand::HideFor(None))
            .into_iter()
            .collect();

        let mut host = Box::new(Self {
            backend,
            engine,
            appearance: PetAppearance::default(),
            still,
            friends,
            sprite_pack: None,
            sprite_pack_error: String::new(),
            menus_dirty: true,
            store,
            summon_shortcut: settings.summon_shortcut.clone(),
            hide_shortcut: settings.hide_shortcut.clone(),
            settings,
            environment,
            crash_guard,
            instance,
            notices: Vec::new(),
            guide: Guide::default(),
            settings_dirty: false,
            save_size_at: None,
            suppress_onboarding,
            suppress_settings_window,
            startup_commands,
            windows: Vec::new(),
            windows_wanted: false,
            watches: HashMap::new(),
            primary_watch: None,
            fullscreen_poll: None,
            fullscreen_queue: VecDeque::new(),
            active_window: None,
            last_cursor: None,
            last_input_ms: 0,
            displays,
            pointer_held: false,
            deferred: Vec::new(),
            visible: true,
            quit: false,
        });
        if registration.summon_conflict {
            if let Some(shortcut) = host.summon_shortcut.take() {
                host.notify(NoticeKind::SummonShortcutConflict, &shortcut);
            }
        }
        if registration.hide_conflict {
            if let Some(shortcut) = host.hide_shortcut.take() {
                host.notify(NoticeKind::HideShortcutConflict, &shortcut);
            }
        }
        if host.settings.notify_crash_stopped {
            host.notify(NoticeKind::CrashLoopStopped, "");
        }
        if host.crash_guard.save_failed() {
            host.notify(NoticeKind::SaveFailed, "");
        }
        if let Some(dir) = host.settings.sprite_pack_dir.clone() {
            host.apply_sprite_pack_dir(&dir, false);
        }
        if dirty {
            host.persist();
        }
        Startup::Running(host)
    }

    pub fn sprite_pack_report(&self) -> Option<&pet_render::PackReport> {
        self.sprite_pack.as_deref().map(|pack| &pack.report)
    }

    pub fn focus_status(&self) -> Option<pet_core::FocusStatus> {
        self.engine.focus_status()
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    pub fn engine_config(&self) -> &PetConfig {
        self.engine.config()
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.settings.locale = locale;
        for notice in &mut self.notices {
            let shortcut = match notice.kind {
                NoticeKind::SummonShortcutConflict => self.settings.summon_shortcut.as_deref(),
                NoticeKind::HideShortcutConflict => self.settings.hide_shortcut.as_deref(),
                NoticeKind::CrashLoopStopped
                | NoticeKind::SaveFailed
                | NoticeKind::LaunchAtLoginUnavailable
                | NoticeKind::SpritePackRights => None,
                NoticeKind::SpritePackFailed => Some(self.sprite_pack_error.as_str()),
            };
            notice.text = notice_text(locale, notice.kind, shortcut.unwrap_or_default());
        }
        self.persist();
    }

    pub fn set_onboarding_completed(&mut self, done: bool) {
        self.guide = Guide::default();
        self.settings.onboarding_completed = done;
        self.persist();
    }

    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    pub fn shortcuts(&self) -> (Option<&str>, Option<&str>) {
        (
            self.summon_shortcut.as_deref(),
            self.hide_shortcut.as_deref(),
        )
    }

    pub fn onboarding_pending(&self) -> bool {
        !self.suppress_onboarding && !self.settings.onboarding_completed
    }

    pub fn suppress_settings_window(&self) -> bool {
        self.suppress_settings_window
    }

    pub fn perched_app(&self) -> Option<&str> {
        let id = self
            .primary_watch
            .or_else(|| self.watches.keys().next().copied())?;
        self.windows
            .iter()
            .find(|window| window.id == id)
            .map(|window| window.owner_name.as_str())
    }

    pub(crate) fn take_menu_update(&mut self) -> bool {
        std::mem::take(&mut self.menus_dirty)
    }

    pub fn context_menu(&self) -> Vec<MenuItem> {
        let mut items = build_pet_context_menu(&self.settings, self.perched_app());
        self.insert_friends(&mut items);
        crate::menu::insert_sprite_pack_menu(
            &mut items,
            self.settings.locale,
            self.sprite_pack.as_ref().map(|p| p.report.frame_count),
        );
        items
    }

    fn insert_friends(&self, items: &mut Vec<MenuItem>) {
        let index = items
            .iter()
            .position(|item| {
                item.children
                    .iter()
                    .any(|c| matches!(c.action, Some(MenuAction::SetLook(_))))
            })
            .map_or(items.len(), |i| i + 1);
        items.splice(
            index..index,
            crate::menu::friend_menu(&self.settings, &self.friends),
        );
    }

    pub fn tray_menu(&self, clock: HostClock) -> Vec<MenuItem> {
        let remaining = self
            .settings
            .timed_hide_until_unix_ms
            .filter(|&until| until != HIDE_UNTIL_SUMMONED)
            .map(|until| until.saturating_sub(clock.unix_ms));
        let mut items = build_tray_menu(
            &self.settings,
            clock.unix_ms,
            self.backend.platform(),
            self.settings.timed_hide_until_unix_ms.is_some(),
            remaining,
        );
        let locale = self.settings.locale;
        if self.onboarding_pending() {
            let index = items.len().saturating_sub(1);
            items.insert(
                index,
                MenuItem::choice(
                    text(locale, Message::OnboardingSkip),
                    MenuAction::SkipGuide,
                    false,
                ),
            );
        }
        let locked = self.engine.click_through();
        let index = items
            .iter()
            .position(|item| item.action == Some(MenuAction::Sleep))
            .unwrap_or(items.len());
        items.insert(
            index,
            MenuItem::choice(
                text(locale, Message::ClickThrough),
                MenuAction::SetClickThrough(!locked),
                locked,
            ),
        );
        crate::menu::insert_focus_menu(&mut items, locale, self.engine.focus_status());
        if let Some((status, at)) = items
            .first_mut()
            .and_then(|item| item.return_at_unix_ms.map(|at| (item, at)))
        {
            let minute = clock.local_minute_of_day(at);
            let time = format!("{:02}:{:02}", minute / 60, minute % 60);
            let returns = text(locale, Message::ReturnsAt).replace("{time}", &time);
            status.label = format!("{} ({returns})", status.label);
        }
        let pinned = self.settings.pet.pinned_display_id.as_deref();
        let monitors = items.iter_mut().find(|item| {
            item.children
                .iter()
                .any(|child| matches!(child.action, Some(MenuAction::PinDisplay(_))))
        });
        if let Some(menu) = monitors {
            menu.children
                .extend(self.displays.iter().enumerate().map(|(index, display)| {
                    MenuItem::choice(
                        monitor_label(locale, index + 1),
                        MenuAction::PinDisplay(Some(display.display_id.clone())),
                        pinned == Some(display.display_id.as_str()),
                    )
                }));
        }
        self.insert_friends(&mut items);
        crate::menu::insert_sprite_pack_menu(
            &mut items,
            locale,
            self.sprite_pack.as_ref().map(|p| p.report.frame_count),
        );
        items
    }

    pub(crate) fn queue_menu(&mut self, action: MenuAction) {
        self.deferred.push(PlatformEvent::MenuAction(action));
    }

    pub fn tick(&mut self, clock: HostClock) -> HostTick {
        let now = clock.mono_ms;
        let mut gathered = Gathered {
            commands: std::mem::take(&mut self.startup_commands),
            ..Gathered::default()
        };
        let mut incoming = std::mem::take(&mut self.deferred);
        incoming.extend(self.backend.drain_platform_events());
        let environment = self.backend.query_environment();
        if environment != self.environment {
            self.environment = environment;
            self.apply_config();
        }
        while let Some(InstanceCommand::OpenSettingsAndSummon) =
            self.instance.as_ref().and_then(InstanceServer::try_recv)
        {
            self.summon(&mut gathered);
            self.open_settings();
        }
        for event in incoming {
            let pointer = matches!(
                event,
                PlatformEvent::PointerDown(_)
                    | PlatformEvent::PointerMove(_)
                    | PlatformEvent::PointerUp(_)
                    | PlatformEvent::InputLost
            );
            if pointer && self.engine.click_through() {
                continue;
            }
            if pointer && gathered.button.is_some() {
                self.deferred.push(event);
            } else {
                self.handle_event(event, clock, &mut gathered);
            }
        }
        if self
            .settings
            .timed_hide_until_unix_ms
            .is_some_and(|until| until != HIDE_UNTIL_SUMMONED && clock.unix_ms >= until)
        {
            self.settings.timed_hide_until_unix_ms = None;
            self.persist();
            gathered.commands.push(PetCommand::HideFor(Some(0)));
        }

        if self.save_size_at.is_some_and(|at| at <= now) {
            self.persist();
        }
        if gathered.resumed || gathered.displays_changed || gathered.summon {
            self.backend.invalidate_surface();
        }
        if gathered.resumed {
            self.pointer_held = false;
            self.last_cursor = None;
            self.deferred.clear();
            gathered.button = None;
            gathered.pointer = None;
            gathered.events.clear();
            gathered.displays_changed = true;
        }
        let cursor = self.backend.query_cursor_and_modifiers();
        let was_down = self.last_cursor.is_some_and(|last| last.primary_down);
        let primary_down = gathered
            .button
            .unwrap_or(cursor.primary_down || self.pointer_held && was_down);
        if self.typed(cursor) && gathered.events.is_empty() {
            gathered.events.push(InputEvent::KeyActivity);
        }
        let mut desktop_icons = Vec::new();
        let windows = (self.windows_wanted && self.visible).then(|| {
            self.windows_wanted = false;
            self.menus_dirty = true;
            self.windows = self.backend.query_windows();
            if self.backend.platform() == PlatformConvention::Windows {
                desktop_icons = self.backend.query_desktop_icons();
            }
            self.windows.clone()
        });
        self.poll_watches(now, &mut gathered.targeted_window_events);
        let fullscreen = self.next_fullscreen_signal(now);
        let displays_changed = gathered.displays_changed.then(|| {
            self.settings_dirty = true;
            self.displays = self.backend.query_displays();
            self.displays.clone()
        });

        let mut group = self.engine.step(&PetInput {
            now_ms: now,
            local_hour: (clock.local_minute_of_day(clock.unix_ms) / 60) as u8,
            cursor: gathered.pointer.unwrap_or(cursor.pos),
            cursor_idle_ms: None,
            primary_down,
            shift_down: cursor.shift_down,
            input_lost: gathered.input_lost,
            events: gathered.events,
            windows,
            desktop_icons,
            window_events: gathered.window_events,
            targeted_window_events: gathered.targeted_window_events,
            active_window: self.active_window,
            pointed_box: None,
            fullscreen,
            displays_changed,
            resumed_from_sleep: gathered.resumed,
            summon: gathered.summon,
            hide: false,
            commands: gathered.commands,
        });
        let output = &mut group.pets[group.focus];
        self.visible = output.visible;
        for request in &output.requests {
            self.handle_request(*request, now);
        }
        self.reconcile_watches(now);
        output.next_wake_ms = self.next_wake(output.next_wake_ms, clock);
        let mut hint = None;
        if self.onboarding_pending() {
            let visible = output.visible && !self.engine.click_through();
            match self.guide.update(now, visible) {
                Some((message, deadline)) if visible => {
                    if let Some(display) = self
                        .displays
                        .iter()
                        .find(|d| d.display_id == output.display_id)
                    {
                        hint = Some(Hint::at(
                            message,
                            self.settings.locale,
                            output.position,
                            self.settings.pet.size_px,
                            display.work_area,
                        ));
                    }
                    output.next_wake_ms =
                        Some(output.next_wake_ms.unwrap_or(deadline).min(deadline));
                }
                None => self.set_onboarding_completed(true),
                _ => {}
            }
        }
        for (index, step) in group.pets.iter().enumerate() {
            let config = self.engine.pets()[index].config();
            let look = if index == 0 {
                self.settings.look
            } else {
                Some(self.friends[index - 1])
            };
            let cached = &mut self.still[index];
            let moving;
            let frame = if !step.visible {
                *cached = None;
                None
            } else if let Some(key) = RestPose::of(step, config.size_px) {
                if !matches!(cached, Some((previous, _)) if *previous == key) {
                    *cached = Some((
                        key,
                        build_frame_with_look(step, config, &self.appearance, look),
                    ));
                }
                cached.as_ref().map(|(_, frame)| frame)
            } else {
                *cached = None;
                moving = build_frame_with_look(step, config, &self.appearance, look);
                Some(&moving)
            };
            self.backend
                .apply_slot(index, index == group.focus, step, frame);
        }
        let output = &group.pets[group.focus];
        self.backend.apply_toy(group.toy.as_ref());
        if let Some(cue) = output.sound_cue {
            self.backend.play_sound(cue);
        }
        self.backend.show_hint(hint);
        self.menus_dirty |= self.settings_dirty;
        if std::mem::take(&mut self.settings_dirty) && self.backend.settings_active() {
            let notice = self
                .notices
                .last()
                .map(|n| n.text.clone())
                .unwrap_or_default();
            let login_state = self.backend.query_launch_at_login();
            self.backend
                .sync_settings(crate::settings::SettingsForm::new(
                    &self.settings,
                    &self.friends,
                    login_state,
                    self.tray_menu(clock),
                    self.shortcuts(),
                    self.onboarding_pending(),
                    notice,
                ));
        }
        HostTick {
            next_wake_ms: output
                .next_wake_ms
                .into_iter()
                .chain(self.save_size_at)
                .min(),
            visible: output.visible,
            quit: self.quit,
        }
    }

    pub fn shutdown(mut self) -> io::Result<()> {
        let saved = self.store.save(&self.settings);
        self.crash_guard.on_clean_shutdown()?;
        saved
    }

    fn handle_event(&mut self, event: PlatformEvent, clock: HostClock, gathered: &mut Gathered) {
        match event {
            PlatformEvent::Hotkey(HotkeyId::Summon) => self.summon(gathered),
            PlatformEvent::Hotkey(HotkeyId::Hide) => self.hide(None, clock, gathered),
            PlatformEvent::MenuAction(action) => self.handle_menu(action, clock, gathered),
            PlatformEvent::SizePreview(px) => {
                let size =
                    px.clamp(crate::store::MIN_SLIDER_SIZE, crate::store::MAX_SLIDER_SIZE) as f32;
                if self.settings.pet.size_px != size {
                    self.settings.pet.size_px = size;
                    self.apply_config();
                    // Update the pet on each tick. Rebuild menus and write the
                    // settings file only after the last drag or wheel event.
                    self.save_size_at = Some(clock.mono_ms.saturating_add(220));
                }
            }
            PlatformEvent::Window(event) => {
                if let Some(id) = self.primary_watch {
                    gathered.targeted_window_events.push((id, event));
                    if let Some(watch) = self.watches.get_mut(&id) {
                        if let Some(bounds) = self.backend.query_single_window(watch.id) {
                            watch.bounds = bounds;
                            watch.sampled_ms = clock.mono_ms;
                        }
                    }
                } else {
                    gathered.window_events.push(event);
                }
            }
            PlatformEvent::ActiveWindow(bounds) => self.active_window = bounds,
            PlatformEvent::Fullscreen(signal) => self.fullscreen_queue.push_back(signal),
            PlatformEvent::DisplaysChanged => gathered.displays_changed = true,
            PlatformEvent::SleepResumed => gathered.resumed = true,
            PlatformEvent::Pointer(input) => gathered.events.push(input),
            PlatformEvent::PointerDown(at) => {
                gathered.pointer = Some(at);
                gathered.button = Some(true);
                gathered.events.push(InputEvent::PrimaryDown);
                self.pointer_held = true;
            }
            PlatformEvent::PointerMove(at) => gathered.pointer = Some(at),
            PlatformEvent::PointerUp(at) => {
                gathered.pointer = Some(at);
                gathered.button = Some(false);
                gathered.events.push(InputEvent::PrimaryUp);
                self.pointer_held = false;
            }
            PlatformEvent::InputLost => {
                gathered.input_lost = true;
                self.pointer_held = false;
            }
            PlatformEvent::QuitRequested => self.quit = true,
        }
    }

    fn handle_menu(&mut self, action: MenuAction, clock: HostClock, gathered: &mut Gathered) {
        match action {
            MenuAction::SummonPet => return self.summon(gathered),
            MenuAction::ComeHere => return gathered.commands.push(PetCommand::ComeHere),
            MenuAction::Sit => return gathered.commands.push(PetCommand::Sit),
            MenuAction::Sleep => return gathered.commands.push(PetCommand::Sleep),
            MenuAction::TimedHide(preset) => {
                return self.hide(preset.duration_ms(), clock, gathered)
            }
            MenuAction::OpenSettings => return self.open_settings(),
            MenuAction::SkipGuide => return self.set_onboarding_completed(true),
            MenuAction::ReplayGuide => {
                self.suppress_onboarding = false;
                self.set_onboarding_completed(false);
                return;
            }
            MenuAction::Locale(locale) => return self.set_locale(locale),
            MenuAction::Quit => return self.quit = true,
            MenuAction::AddFriend(look) => {
                let count = self.friends.len() + 2;
                if count <= pet_core::MAX_PETS
                    && self.backend.resize_group(count)
                    && self.engine.add(look.species())
                {
                    self.friends.push(look);
                    self.still.push(None);
                    self.settings.friends = self.friends.clone();
                    self.persist();
                }
                return;
            }
            MenuAction::RemoveFriend => {
                if self.friends.pop().is_some() {
                    self.engine.remove_last();
                    self.still.pop();
                    self.backend.resize_group(self.friends.len() + 1);
                    self.settings.friends = self.friends.clone();
                    self.persist();
                }
                return;
            }
            MenuAction::RemoveFriendAt(idx) => {
                if idx < self.friends.len() && self.engine.remove_at(idx + 1) {
                    self.friends.remove(idx);
                    self.still.remove(idx + 1);
                    self.backend.resize_group(self.friends.len() + 1);
                    self.settings.friends = self.friends.clone();
                    self.persist();
                }
                return;
            }
            MenuAction::Together(kind) => return self.engine.gather(kind),
            MenuAction::TossToy => {
                let origin = self.last_cursor.map(|c| c.pos);
                self.engine.toss_toy(origin);
                return;
            }
            MenuAction::StartFocus(duration_ms) => {
                self.engine
                    .apply_focus_command(pet_core::FocusCommand::Start(duration_ms));
                self.menus_dirty = true;
                return;
            }
            MenuAction::CancelFocus => {
                self.engine
                    .apply_focus_command(pet_core::FocusCommand::Cancel);
                self.menus_dirty = true;
                return;
            }
            MenuAction::SetLook(look) => {
                let current =
                    pet_render::PetLook::resolve(self.settings.pet.species, self.settings.look);
                if self.sprite_pack.is_some() {
                    self.clear_sprite_pack(false);
                } else if current == look {
                    return;
                }
                self.settings.pet.species = look.species();
                self.settings.look = Some(look);
                self.still[0] = None;
                self.backend.invalidate_surface();
            }
            MenuAction::ChooseSpritePack => {
                if let Some(dir) = self.backend.pick_sprite_pack_folder() {
                    self.apply_sprite_pack_dir(&dir, true);
                }
                return;
            }
            MenuAction::LoadSpritePack(dir) => {
                self.apply_sprite_pack_dir(&dir, true);
                return;
            }
            MenuAction::ClearSpritePack => {
                self.clear_sprite_pack(true);
                return;
            }
            MenuAction::SetActivityRange(range) => self.settings.pet.activity_range = range,
            MenuAction::SetLiveliness(level) => self.settings.pet.liveliness = level,
            MenuAction::PinDisplay(id) => self.settings.pet.pinned_display_id = id,
            MenuAction::SetSize(size) => {
                self.settings.pet.size_px = (size as f32).clamp(MIN_SIZE_PX, MAX_SIZE_PX);
            }
            MenuAction::ToggleSound => {
                self.settings.pet.sound_enabled = !self.settings.pet.sound_enabled;
            }
            MenuAction::ToggleCaptureExclusion => {
                if !self.backend.supports_capture_exclusion()
                    || self.backend.platform() != PlatformConvention::Windows
                {
                    return;
                }
                self.settings.exclude_from_capture = !self.settings.exclude_from_capture;
                self.backend
                    .set_capture_exclusion(self.settings.exclude_from_capture);
            }
            MenuAction::SetClickThrough(enabled) => {
                self.engine.set_click_through(enabled);
                self.settings_dirty = true;
                if enabled {
                    self.pointer_held = false;
                    self.deferred.clear();
                }
                return;
            }
            MenuAction::AllowApp(app) => {
                self.settings.pet.excluded_apps.retain(|item| item != &app)
            }
            MenuAction::SetDirectGrab(enabled) => self.settings.pet.direct_grab = enabled,
            MenuAction::SetHighRefresh(enabled) => self.settings.uncapped_high_refresh = enabled,
            MenuAction::SetModifier(enabled) => {
                self.settings.pet.modifier_override_enabled = enabled
            }
            MenuAction::SetReducedMotion(enabled) => self.settings.pet.reduced_motion = enabled,
            MenuAction::SetLaunchAtLogin(enabled) => {
                match self.backend.set_launch_at_login(enabled) {
                    Ok(actual) => {
                        self.settings.launch_at_login = actual;
                        self.notices
                            .retain(|n| n.kind != NoticeKind::LaunchAtLoginUnavailable);
                    }
                    Err(_) => {
                        self.settings.launch_at_login =
                            self.backend.query_launch_at_login().is_enabled();
                        self.notify(NoticeKind::LaunchAtLoginUnavailable, "");
                    }
                }
            }
            MenuAction::ExcludeApp(app) => {
                let excluded = &mut self.settings.pet.excluded_apps;
                if !excluded
                    .iter()
                    .any(|known| known.to_lowercase() == app.to_lowercase())
                {
                    excluded.push(app.clone());
                }
                gathered.commands.push(PetCommand::ExcludeApp(app));
            }
        }
        self.apply_config();
        self.persist();
    }

    fn clear_sprite_pack(&mut self, persist: bool) {
        self.sprite_pack = None;
        self.settings.sprite_pack_dir = None;
        self.backend.set_sprite_pack(None);
        self.still[0] = None;
        self.backend.invalidate_surface();
        self.notices.retain(|n| {
            !matches!(
                n.kind,
                NoticeKind::SpritePackRights | NoticeKind::SpritePackFailed
            )
        });
        self.menus_dirty = true;
        if persist {
            self.persist();
        }
    }

    fn apply_sprite_pack_dir(&mut self, dir: &str, persist: bool) {
        match pet_render::SpritePack::from_dir(Path::new(dir)) {
            Ok(pack) => {
                let arc = Arc::new(pack);
                self.sprite_pack = Some(Arc::clone(&arc));
                self.settings.sprite_pack_dir = Some(dir.to_string());
                self.backend.set_sprite_pack(Some(arc));
                self.still[0] = None;
                self.backend.invalidate_surface();
                self.notices
                    .retain(|n| n.kind != NoticeKind::SpritePackFailed);
                self.notify(NoticeKind::SpritePackRights, "");
                self.menus_dirty = true;
                if persist {
                    self.persist();
                }
            }
            Err(report) => {
                let reason = if let Some(issue) = report.errors.first() {
                    format!("{}: {}", issue.file, issue.reason)
                } else if !report.missing_required.is_empty() {
                    format!("missing required frames {:?}", report.missing_required)
                } else {
                    "no valid numbered PNG frames found".to_string()
                };
                self.sprite_pack_error = reason.clone();
                self.notices
                    .retain(|n| n.kind != NoticeKind::SpritePackFailed);
                self.notify(NoticeKind::SpritePackFailed, &reason);
                self.menus_dirty = true;
            }
        }
    }

    fn apply_config(&mut self) {
        self.engine
            .set_config(engine_config(&self.settings.pet, self.environment));
    }

    fn summon(&mut self, gathered: &mut Gathered) {
        gathered.summon = true;
        gathered
            .commands
            .retain(|command| !matches!(command, PetCommand::HideFor(_)));
        if self.settings.timed_hide_until_unix_ms.take().is_some() {
            self.persist();
        }
    }

    fn hide(&mut self, duration_ms: Option<u64>, clock: HostClock, gathered: &mut Gathered) {
        gathered.summon = false;
        gathered.commands.push(PetCommand::HideFor(None));
        self.settings.timed_hide_until_unix_ms =
            Some(duration_ms.map_or(HIDE_UNTIL_SUMMONED, |duration| {
                clock.unix_ms.saturating_add(duration)
            }));
        self.persist();
    }

    fn open_settings(&mut self) {
        self.settings_dirty = true;
        self.backend.open_settings_window();
        if std::mem::take(&mut self.settings.notify_crash_stopped) {
            self.persist();
        }
    }

    fn notify(&mut self, kind: NoticeKind, shortcut: &str) {
        if self.notices.iter().any(|notice| notice.kind == kind) {
            return;
        }
        let text = notice_text(self.settings.locale, kind, shortcut);
        self.notices.push(Notice { kind, text });
    }

    fn persist(&mut self) {
        self.save_size_at = None;
        self.settings_dirty = true;
        if self.store.save(&self.settings).is_err() {
            self.notify(NoticeKind::SaveFailed, "");
        }
    }

    fn typed(&mut self, cursor: CursorSample) -> bool {
        let Some(previous) = self.last_cursor.replace(cursor) else {
            self.last_input_ms = cursor.last_system_input_ms;
            return false;
        };
        let advanced =
            cursor.last_system_input_ms > self.last_input_ms.saturating_add(INPUT_JITTER_MS);
        let mouse_or_modifier = cursor.pos != previous.pos
            || cursor.primary_down != previous.primary_down
            || cursor.shift_down
            || previous.shift_down;
        let clock_reset = cursor.last_system_input_ms < previous.last_system_input_ms;
        if advanced || mouse_or_modifier || clock_reset {
            self.last_input_ms = cursor.last_system_input_ms;
        }
        advanced && !mouse_or_modifier
    }

    fn poll_watches(&mut self, now: u64, events: &mut Vec<(u64, TrackedWindowEvent)>) {
        if !self.visible || self.watches.is_empty() {
            return;
        }
        let due: Vec<u64> = self
            .watches
            .values()
            .filter(|w| now >= w.next_poll_ms())
            .map(|w| w.id)
            .collect();
        let mut closed = Vec::new();
        for id in due {
            let Some(bounds) = self.backend.query_single_window(id) else {
                events.push((id, TrackedWindowEvent::Closed));
                closed.push(id);
                continue;
            };
            let Some(watch) = self.watches.get_mut(&id) else {
                continue;
            };
            let previous = watch.bounds;
            let elapsed_ms = now.saturating_sub(watch.sampled_ms).max(1);
            watch.bounds = bounds;
            watch.sampled_ms = now;
            if bounds == previous {
                continue;
            }
            watch.moving_until_ms = now + WATCH_SETTLE_MS;
            if bounds.width != previous.width || bounds.height != previous.height {
                events.push((id, TrackedWindowEvent::Resized(bounds)));
            } else {
                let (dx, dy) = (bounds.x - previous.x, bounds.y - previous.y);
                events.push((
                    id,
                    TrackedWindowEvent::Moved {
                        dx,
                        dy,
                        speed_px_s: dx.hypot(dy) * 1000.0 / elapsed_ms as f32,
                    },
                ));
            }
        }
        if !closed.is_empty() {
            for id in closed {
                self.watches.remove(&id);
            }
            self.sync_primary_watch();
        }
    }

    fn next_fullscreen_signal(&mut self, now: u64) -> Option<FullscreenSignal> {
        if let Some(signal) = self.fullscreen_queue.pop_front() {
            return Some(signal);
        }
        let poll = self
            .fullscreen_poll
            .as_mut()
            .filter(|poll| now >= poll.next_ms)?;
        poll.next_ms = now + poll.interval_ms;
        Some(FullscreenSignal::SingleWindow {
            window_id: poll.window_id,
            bounds: self.backend.query_single_window(poll.window_id),
        })
    }

    fn handle_request(&mut self, request: ShellRequest, now: u64) {
        match request {
            ShellRequest::QueryWindowList => self.windows_wanted = true,
            ShellRequest::WatchWindow(id) => self.add_watch(id, now),
            ShellRequest::UnwatchWindow => {
                if !self.watches.is_empty() {
                    self.watches.clear();
                    self.sync_primary_watch();
                }
            }
            ShellRequest::PollFullscreenWindow {
                window_id,
                interval_ms,
            } => {
                let interval_ms = u64::from(interval_ms);
                self.fullscreen_poll = Some(FullscreenPoll {
                    window_id,
                    interval_ms,
                    next_ms: now + interval_ms,
                });
            }
            ShellRequest::StopFullscreenPoll => self.fullscreen_poll = None,
            ShellRequest::ClearStuckHold => self.pointer_held = false,
        }
    }

    fn add_watch(&mut self, id: u64, now: u64) {
        if self.watches.contains_key(&id) {
            return;
        }
        let listed = self.windows.iter().find(|window| window.id == id);
        let bounds = self
            .backend
            .query_single_window(id)
            .or_else(|| listed.map(|window| window.bounds));
        if let Some(bounds) = bounds {
            self.watches.insert(
                id,
                Watch {
                    id,
                    bounds,
                    sampled_ms: now,
                    moving_until_ms: 0,
                },
            );
            self.sync_primary_watch();
        }
    }

    fn reconcile_watches(&mut self, now: u64) {
        let active = self.engine.watched_windows();
        let before_len = self.watches.len();
        self.watches.retain(|id, _| active.contains(id));
        let mut changed = self.watches.len() != before_len;
        for id in active {
            if !self.watches.contains_key(&id) {
                self.add_watch(id, now);
                changed = true;
            }
        }
        if changed {
            self.sync_primary_watch();
        }
    }

    fn sync_primary_watch(&mut self) {
        let next = self
            .engine
            .watched_windows()
            .into_iter()
            .find(|id| self.watches.contains_key(id))
            .or_else(|| self.watches.keys().next().copied());
        if self.primary_watch != next {
            self.primary_watch = next;
            self.backend.watch_window(next);
        }
        self.menus_dirty = true;
    }

    fn next_wake(&self, engine: Option<u64>, clock: HostClock) -> Option<u64> {
        let now = clock.mono_ms;
        let expiry = self
            .settings
            .timed_hide_until_unix_ms
            .filter(|&until| until != HIDE_UNTIL_SUMMONED)
            .map(|until| now.saturating_add(until.saturating_sub(clock.unix_ms)));
        let watch = self
            .visible
            .then(|| self.watches.values().map(Watch::next_poll_ms).min())
            .flatten();
        let fullscreen = self.fullscreen_poll.as_ref().map(|poll| poll.next_ms);
        let pending = (self.windows_wanted && self.visible
            || !self.fullscreen_queue.is_empty()
            || !self.deferred.is_empty())
        .then_some(now + FRAME_MS);
        [engine, expiry, watch, fullscreen, pending]
            .into_iter()
            .flatten()
            .min()
    }
}
