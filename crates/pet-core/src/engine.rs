mod contact;
mod group;
pub use group::{GroupFrame, PetGroup, Together, MAX_PETS};
mod scene;

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::action::{
    ActionKind, BlendState, Facing, InterruptPriority, MicroMotionScheduler, MicroWindow,
    MovementMode, OverlayMicroMotion, SoundCue, BLEND_MS,
};
use crate::config::{ActivityRange, BodyProfile, Liveliness, PetConfig};
use crate::fullscreen::{FullscreenAction, FullscreenGuard, WindowsFullscreenSignal};
use crate::geometry::{
    clamp_to_work_areas, display_by_id, display_for_rect, DisplayInfo, Footprint, Point, Rect,
};
use crate::interaction::{
    classify_gesture, inside_window_interior, typing_vacate_target, CursorShape, Gesture,
    GuardDecision, GuardFrame, InteractionGuard,
};
use crate::lure::{
    recommended_cursor_poll_hz, InterestBand, InterestTracker, LureMood, LureSample,
};
use crate::physics::{
    hit_test_grab_zone, hold_milestone, stride_phase_for_distance, GrabZone, HoldMilestone,
    HoldPhysics, HoldPose,
};
use crate::variation::{MotionVariant, Repertoire};
use crate::windows::{
    build_desktop_icon_surfaces, build_perch_surfaces, score_surfaces, PerchConfig, PerchSurface,
    SurfaceKind, WindowSnapshot, MIN_BOX_HEIGHT, MIN_BOX_WIDTH, MIN_PERCH_HEIGHT, MIN_PERCH_WIDTH,
};

pub const FRAME_MS: u64 = 16;
const HOUR_MS: u64 = 3_600_000;
const BUDGET_MARGIN_MS: u64 = 50;
const SETTLE_MS: u64 = 2000;
const FOREVER_MS: u64 = u64::MAX / 4;
const REFERENCE_SIZE_PX: f32 = 240.0;
const WALK_SPEED: f32 = 90.0;
const RUN_SPEED: f32 = 260.0;
const CLIMB_SPEED: f32 = 60.0;
const STALK_SPEED: f32 = 50.0;
const CHASE_SPEED: f32 = 150.0;
const URGENT_SPEED: f32 = 520.0;
const FOLLOW_OFFSET_PX: f32 = 75.0;
const FOLLOW_NEAR_PX: f32 = 60.0;
const FOLLOW_FAR_PX: f32 = 90.0;
const CATCH_STILL_MS: u64 = 250;
const ABANDON_PX: f32 = 900.0;
const ABANDON_SPEED: f32 = 1500.0;
const TAP_WINDOW_MS: u64 = 400;
const TAP_DISTANCE_PX: f32 = 12.0;
const SPEED_WINDOW_MS: u64 = 250;
const SHAKE_SPEED: f32 = 900.0;
const SHAKE_WINDOW_MS: u64 = 1000;
const SNAP_PX: f32 = 24.0;
const SCRUFF_MEMORY_MS: u64 = 300_000;
const AVOID_PX: f32 = 220.0;
const AVOID_TARGET_PX: f32 = 320.0;
const EDGE_REACH_PX: f32 = 8.0;

#[derive(Clone, Debug)]
pub struct Rng64 {
    state: u64,
}

impl Rng64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range_f32(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next_f32()
    }

    pub fn range_ms(&mut self, low: u64, high: u64) -> u64 {
        low + self.next_u64() % (high - low + 1)
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.next_f32() < probability
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Temperament {
    pub energy: f32,
    pub curiosity: f32,
    pub playfulness: f32,
    pub comfort: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PetStats {
    pub energy: f32,
    pub curiosity: f32,
    pub playfulness: f32,
    pub comfort: f32,
    pub baseline: Temperament,
}

impl PetStats {
    pub fn from_rng(rng: &mut Rng64) -> Self {
        let mut trait_level = || 0.5 + rng.range_f32(-0.15, 0.15);
        let baseline = Temperament {
            energy: trait_level(),
            curiosity: trait_level(),
            playfulness: trait_level(),
            comfort: trait_level(),
        };
        Self {
            energy: baseline.energy,
            curiosity: baseline.curiosity,
            playfulness: baseline.playfulness,
            comfort: baseline.comfort,
            baseline,
        }
    }

    fn after(&mut self, action: ActionKind) {
        match action {
            ActionKind::Sleep => self.energy += 0.2,
            action if action.is_movement() => {
                self.energy -= 0.02;
                self.playfulness -= 0.02;
            }
            _ => {
                self.playfulness += 0.01;
                self.curiosity += 0.01;
            }
        }
        let settle = |value: f32, base: f32| (value + (base - value) * 0.05).clamp(0.0, 1.0);
        self.energy = settle(self.energy, self.baseline.energy);
        self.curiosity = settle(self.curiosity, self.baseline.curiosity);
        self.playfulness = settle(self.playfulness, self.baseline.playfulness);
        self.comfort = settle(self.comfort, self.baseline.comfort);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CircadianBias {
    pub sleepy: f32,
    pub stretch: f32,
    pub slow_walk: f32,
    pub playful: f32,
}

pub fn circadian_bias(local_hour: u8) -> CircadianBias {
    let mut bias = CircadianBias::default();
    match local_hour % 24 {
        23 | 0..=5 => bias.sleepy = 1.0,
        6..=8 => {
            bias.stretch = 1.0;
            bias.slow_walk = 1.0;
        }
        18..=20 => bias.playful = 1.0,
        _ => {}
    }
    bias
}

#[derive(Clone, Debug, Default)]
struct MotionBudget {
    intervals: VecDeque<(u64, u64)>,
}

impl MotionBudget {
    fn record(&mut self, start: u64, end: u64) {
        if end > start {
            self.intervals.push_back((start, end));
        }
    }

    fn allows(&mut self, now: u64, planned: u64, ratio: f64) -> bool {
        let from = now.saturating_sub(HOUR_MS);
        while self.intervals.front().is_some_and(|&(_, end)| end <= from) {
            self.intervals.pop_front();
        }
        let used: u64 = self
            .intervals
            .iter()
            .map(|&(start, end)| end - start.max(from))
            .sum();
        (used + planned) as f64 <= ratio * HOUR_MS as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TrackedWindowEvent {
    Moved { dx: f32, dy: f32, speed_px_s: f32 },
    Resized(Rect),
    Minimized,
    Closed,
    Maximized,
    Occluded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PetCommand {
    ComeHere,
    Sit,
    Sleep,
    HideFor(Option<u64>),
    ExcludeApp(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShellRequest {
    QueryWindowList,
    WatchWindow(u64),
    UnwatchWindow,
    PollFullscreenWindow { window_id: u64, interval_ms: u32 },
    StopFullscreenPoll,
    ClearStuckHold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputEvent {
    PrimaryDown,
    PrimaryUp,
    SecondaryDown,
    KeyActivity,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FullscreenSignal {
    Native(bool),
    Windows(WindowsFullscreenSignal),
    Borderless {
        windows: Vec<WindowSnapshot>,
        menu_bar_visible: bool,
    },
    SingleWindow {
        window_id: u64,
        bounds: Option<Rect>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct PetInput {
    pub now_ms: u64,
    pub local_hour: u8,
    pub cursor: Point,
    pub cursor_idle_ms: Option<u64>,
    pub primary_down: bool,
    pub shift_down: bool,
    pub input_lost: bool,
    pub events: Vec<InputEvent>,
    pub windows: Option<Vec<WindowSnapshot>>,
    pub desktop_icons: Vec<Rect>,
    pub window_events: Vec<TrackedWindowEvent>,
    pub targeted_window_events: Vec<(u64, TrackedWindowEvent)>,
    pub active_window: Option<Rect>,
    pub pointed_box: Option<Rect>,
    pub fullscreen: Option<FullscreenSignal>,
    pub displays_changed: Option<Vec<DisplayInfo>>,
    pub resumed_from_sleep: bool,
    pub summon: bool,
    pub hide: bool,
    pub commands: Vec<PetCommand>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepOutput {
    pub position: Point,
    pub display_id: String,
    pub facing: Facing,
    pub mode: MovementMode,
    pub action: ActionKind,
    pub priority: InterruptPriority,
    pub phase: f32,
    pub stride_phase: f32,
    pub asleep: bool,
    pub visible: bool,
    pub blend: Option<BlendState>,
    pub overlay: OverlayMicroMotion,
    pub hold: Option<HoldPose>,
    pub milestone: Option<HoldMilestone>,
    pub input_window_enabled: bool,
    pub cursor_shape: CursorShape,
    pub interest: f32,
    pub cursor_poll_hz: u16,
    pub decision: Option<ActionKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound_cue: Option<SoundCue>,
    pub requests: Vec<ShellRequest>,
    pub next_wake_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct Step {
    action: ActionKind,
    priority: InterruptPriority,
    duration_ms: u64,
    to: Option<Point>,
    arc_px: f32,
}

impl Step {
    fn still(action: ActionKind, priority: InterruptPriority, duration_ms: u64) -> Self {
        Self {
            action,
            priority,
            duration_ms,
            to: None,
            arc_px: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Motion {
    from: Point,
    to: Point,
    arc_px: f32,
}

impl Motion {
    fn at(&self, t: f32) -> Point {
        Point::new(
            self.from.x + (self.to.x - self.from.x) * t,
            self.from.y + (self.to.y - self.from.y) * t - self.arc_px * 4.0 * t * (1.0 - t),
        )
    }

    fn crosses(&self, window: &Rect) -> bool {
        (1..=64).any(|i| inside_window_interior(self.at(i as f32 / 64.0), window))
    }
}

#[derive(Clone, Debug)]
struct Perch {
    window_id: u64,
    bounds: Rect,
    owner: String,
    is_box: bool,
}

impl Perch {
    fn from_window(window: &WindowSnapshot) -> Self {
        Self {
            window_id: window.parent_window_id.unwrap_or(window.id),
            bounds: window.bounds,
            owner: window.owner_name.clone(),
            is_box: window.is_box,
        }
    }
}

#[derive(Clone, Debug)]
struct HoldSession {
    physics: HoldPhysics,
    asleep: bool,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    at: u64,
    origin: Point,
    zone: GrabZone,
}

#[derive(Clone, Copy, Debug, Default)]
struct KeyPose {
    action: ActionKind,
    phase: f32,
    variation: MotionVariant,
}

#[derive(Clone, Debug)]
struct WindowCache {
    windows: Arc<[WindowSnapshot]>,
    surfaces: Arc<[PerchSurface]>,
}

#[derive(Clone, Debug)]
pub struct PetEngine {
    config: PetConfig,
    profile: BodyProfile,
    displays: Vec<DisplayInfo>,
    rng: Rng64,
    stats: PetStats,
    started: bool,
    now_ms: u64,
    local_hour: u8,
    position: Point,
    facing: Facing,
    tracking: crate::tracking::Tracking,
    secondary: crate::tracking::SecondaryDynamics,
    action: ActionKind,
    priority: InterruptPriority,
    started_ms: u64,
    ends_ms: u64,
    motion: Option<Motion>,
    queue: VecDeque<Step>,
    repertoire: Repertoire,
    variation: MotionVariant,
    shown: KeyPose,
    shown_facing: Facing,
    blend_from: Option<(KeyPose, u64)>,
    stride_phase: f32,
    hold: Option<HoldSession>,
    press: Option<Press>,
    button_was_up: bool,
    click_through: bool,
    guard: InteractionGuard,
    fullscreen: FullscreenGuard,
    hidden: bool,
    lure: InterestTracker,
    following: bool,
    follow_velocity: Point,
    micro: MicroMotionScheduler,
    move_budget: MotionBudget,
    micro_budget: MotionBudget,
    spending_since: Option<u64>,
    perch: Option<Perch>,
    windows: Arc<[WindowSnapshot]>,
    surfaces: Arc<[PerchSurface]>,
    scene: scene::Scene,
    turn: group::Turn,
    perch_wanted: bool,
    last_autonomous: Option<ActionKind>,
    walks_since_run: u8,
    decision: Option<ActionKind>,
    cursor: Point,
    cursor_moved_ms: u64,
    cursor_history: VecDeque<(u64, Point)>,
    avoid_until_ms: u64,
    scruff_grabs: VecDeque<u64>,
    settle_until_ms: Option<u64>,
    shakes: VecDeque<(u64, f32)>,
    summon_pending: bool,
    pending_sound: Option<SoundCue>,
    requests: Vec<ShellRequest>,
}

impl PetEngine {
    pub fn new(seed: u64, config: PetConfig, initial_displays: Vec<DisplayInfo>) -> Self {
        let mut rng = Rng64::new(seed);
        let stats = PetStats::from_rng(&mut rng);
        let profile = config.species.body_profile(config.size_px);
        let mut engine = Self {
            turn: Default::default(),
            config,
            profile,
            displays: initial_displays,
            rng,
            stats,
            started: false,
            now_ms: 0,
            local_hour: 12,
            position: Point::default(),
            facing: Facing::Right,
            tracking: Default::default(),
            secondary: Default::default(),
            action: ActionKind::Stand,
            priority: InterruptPriority::Autonomous,
            started_ms: 0,
            ends_ms: 0,
            motion: None,
            queue: VecDeque::new(),
            repertoire: Repertoire::new(seed),
            variation: MotionVariant::Regular,
            shown: KeyPose::default(),
            shown_facing: Facing::Right,
            blend_from: None,
            stride_phase: 0.0,
            hold: None,
            press: None,
            button_was_up: false,
            click_through: false,
            guard: InteractionGuard::default(),
            fullscreen: FullscreenGuard::new(),
            hidden: false,
            lure: InterestTracker::default(),
            following: false,
            follow_velocity: Point::default(),
            micro: MicroMotionScheduler::default(),
            move_budget: MotionBudget::default(),
            micro_budget: MotionBudget::default(),
            spending_since: None,
            perch: None,
            windows: Arc::default(),
            surfaces: Arc::default(),
            scene: scene::Scene::default(),
            perch_wanted: false,
            last_autonomous: None,
            walks_since_run: 0,
            decision: None,
            cursor: Point::default(),
            cursor_moved_ms: 0,
            cursor_history: VecDeque::new(),
            avoid_until_ms: 0,
            scruff_grabs: VecDeque::new(),
            settle_until_ms: None,
            shakes: VecDeque::new(),
            summon_pending: false,
            pending_sound: None,
            requests: Vec::new(),
        };
        let start = engine
            .allowed_displays()
            .iter()
            .find(|d| d.is_primary)
            .or_else(|| engine.allowed_displays().first())
            .map(|d| Point::new(d.work_area.center().x, d.work_area.bottom()));
        engine.position = start.unwrap_or_default();
        engine
    }

    pub fn config(&self) -> &PetConfig {
        &self.config
    }

    pub fn stats(&self) -> &PetStats {
        &self.stats
    }

    pub fn support_point(&self) -> Option<Point> {
        let bounds = self.perch.as_ref()?.bounds;
        let target = self.motion.map_or(self.position, |m| m.to);
        Some(match self.scene.contact {
            Some(SurfaceKind::WindowBottom) => Point::new(target.x, bounds.bottom() - 1.),
            Some(SurfaceKind::WindowLeft) => {
                Point::new(bounds.left(), target.y - self.config.size_px * 0.3)
            }
            Some(SurfaceKind::WindowRight) => {
                Point::new(bounds.right() - 1., target.y - self.config.size_px * 0.3)
            }
            _ => Point::new(target.x, bounds.top()),
        })
    }

    pub fn surfaces(&self) -> &[PerchSurface] {
        &self.surfaces
    }

    pub fn held_zone(&self) -> Option<GrabZone> {
        self.hold.as_ref().map(|hold| hold.physics.zone())
    }

    pub fn click_through(&self) -> bool {
        self.click_through
    }

    pub fn set_click_through(&mut self, enabled: bool) {
        self.click_through = enabled;
        if enabled {
            if self.scene.contact.is_some() {
                self.drop_from_window(Vec::new(), ActionKind::Land);
            }
            self.scene.forget_hover();
            self.scene.focus = None;
            self.press = None;
            self.release(true);
            self.guard.cancel_pointer();
        }
    }

    pub fn set_config(&mut self, config: PetConfig) {
        if self.config.species != config.species
            || (config.reduced_motion && !self.config.reduced_motion)
        {
            self.variation = MotionVariant::Regular;
            self.shown.variation = MotionVariant::Regular;
            self.blend_from = None;
            self.secondary.reset();
        }
        let interrupted_grab =
            self.config.species != config.species && (self.hold.is_some() || self.press.is_some());
        let display_changed = self.config.pinned_display_id != config.pinned_display_id;
        let geometry_changed =
            interrupted_grab || display_changed || self.config.size_px != config.size_px;
        self.scene.forget_hover();
        self.scene.focus = None;
        if geometry_changed || self.config.species != config.species {
            self.guard.cancel_pointer();
        }
        let leave_edge = self.scene.contact.is_some()
            && (geometry_changed
                || config.reduced_motion
                || !config.modifier_override_enabled
                || config.species != self.config.species);
        self.profile = config.species.body_profile(config.size_px);
        self.config = config;
        if leave_edge {
            self.position = self.clamp(self.position);
            self.press = None;
            self.drop_from_window(Vec::new(), ActionKind::Land);
            return;
        }
        if !geometry_changed {
            return;
        }
        self.surfaces = Arc::default();
        self.press = None;
        if self.hold.take().is_some() {
            self.requests.push(ShellRequest::ClearStuckHold);
        }
        if self.motion.is_none() && !self.hidden {
            if !display_changed
                && self.perch.is_none()
                && self.action.is_rest()
                && self.queue.is_empty()
                && !self.following
            {
                self.position = self.clamp(self.position);
                return;
            }
            if let Some(perch) = &self.perch {
                if let Some((position, loaf)) =
                    self.fit_perch(perch.bounds, self.position.x, perch.is_box)
                {
                    self.position = position;
                    self.rest_on_edge(loaf);
                    return;
                }
            }
        }
        self.detach();
        self.position = self.clamp(self.position);
        if !self.hidden {
            self.force(vec![Self::stand(1_000)]);
        }
    }

    pub fn place_at(&mut self, position: Point) {
        self.position = position;
        self.motion = None;
        self.queue.clear();
    }

    pub fn perch_on(&mut self, window: &WindowSnapshot) {
        let bounds = window.bounds;
        let Some((seat, loaf)) = self.fit_perch(bounds, self.position.x, window.is_box) else {
            return;
        };
        self.position = seat;
        self.attach(Perch::from_window(window));
        self.rest_on_edge(loaf);
    }

    pub fn play(&mut self, action: ActionKind) -> bool {
        use ActionKind::*;
        let priority = action.base_priority();
        if self.hidden || priority < self.current_priority() {
            return false;
        }
        if action.is_held() {
            let (zone, held_ms) = match action {
                GrabStart => (GrabZone::Bottom, 0),
                HoldScruff => (GrabZone::Scruff, 200),
                HoldArmpits => (GrabZone::Armpits, 200),
                HoldBelly => (GrabZone::Belly, 200),
                Squirm => (GrabZone::Scruff, 3_000),
                _ => (GrabZone::Bottom, 200),
            };
            self.begin_hold(zone, held_ms);
            self.force(vec![Step::still(action, priority, FOREVER_MS)]);
            return true;
        }
        self.hold = None;
        let ahead = match self.facing {
            Facing::Right => 1.0,
            Facing::Left => -1.0,
        };
        let along = |dx: f32, dy: f32| Point::new(self.position.x + dx, self.position.y + dy);
        let target = match action {
            Walk | Run | Stalk => Some(self.clamp(along(600.0 * ahead, 0.0))),
            Climb => Some(self.clamp(along(0.0, -600.0))),
            Jump | Fly => Some(self.clamp(along(150.0 * ahead, 0.0))),
            Land | Splat => Some(self.position),
            _ => None,
        };
        let step = match (action, target) {
            (Walk | Run | Stalk | Climb, Some(to)) => self.travel(action, priority, to),
            (Jump | Fly, Some(to)) => Step {
                action,
                priority,
                duration_ms: 450,
                to: Some(to),
                arc_px: self.config.size_px * 0.25,
            },
            (Sleep, _) => Step::still(action, priority, 120_000),
            (Sit | DangleLegs | Hang | Peek | Stand | Loaf, _) => {
                Step::still(action, priority, 30_000)
            }
            (Splat, _) => Step::still(action, priority, 1_200),
            (Startle | PawTap, _) => Step::still(action, priority, 700),
            (Land, _) => Step::still(action, priority, 300),
            _ => Step::still(action, priority, 1_500),
        };
        self.force(vec![step]);
        true
    }

    pub fn step(&mut self, input: &PetInput) -> StepOutput {
        self.step_shared(input, &mut None)
    }

    fn step_shared(&mut self, input: &PetInput, cache: &mut Option<WindowCache>) -> StepOutput {
        let dt_ms = if self.started {
            input.now_ms.saturating_sub(self.now_ms)
        } else {
            0
        };
        self.now_ms = self.now_ms.max(input.now_ms);
        self.local_hour = input.local_hour;
        self.decision = None;
        if !self.started {
            self.started = true;
            self.scene.last_jump = self.now_ms;
            self.started_ms = self.now_ms;
            self.ends_ms = self.now_ms + 1_000;
            self.cursor = input.cursor;
            self.cursor_moved_ms = self.now_ms;
        }
        self.track_cursor(input.cursor);
        let topology_changed = self.apply_displays(input);
        self.apply_visibility(input);
        for event in &input.events {
            if *event == InputEvent::KeyActivity {
                self.guard.note_key(self.now_ms);
            }
        }
        let interrupted =
            self.hidden || input.resumed_from_sleep || topology_changed || input.input_lost;
        let just_pressed = self.button_was_up && input.primary_down;
        self.button_was_up = !interrupted && !input.primary_down;
        if interrupted {
            self.guard.cancel_pointer();
            self.press = None;
        }
        if self.hidden {
            return self.output(
                input,
                GuardDecision::default(),
                OverlayMicroMotion::default(),
            );
        }
        if input.resumed_from_sleep {
            self.begin_settle();
        }
        if self.apply_settle() {
            return self.output(
                input,
                GuardDecision::default(),
                OverlayMicroMotion::default(),
            );
        }
        if (self.scene.contact.is_some() || self.scene.interior && self.motion.is_some())
            && self.guard.is_typing(self.now_ms)
        {
            self.drop_from_window(Vec::new(), ActionKind::Land);
        }
        if self.hold.is_none() {
            self.advance(input, dt_ms);
        }
        let guard = if self.turn.background {
            GuardDecision::default()
        } else {
            self.apply_pointer(input, topology_changed, just_pressed)
        };
        self.apply_hold(input);
        self.apply_commands(input);
        if let Some((kind, to, other)) = self.turn.formation.take() {
            self.summon_pending = false;
            self.join_group(kind, to, other);
        } else if std::mem::take(&mut self.summon_pending) {
            self.summon();
        }
        self.apply_windows(input, cache);
        if !self.turn.background {
            self.apply_lure(input, dt_ms);
        }
        self.apply_typing(input);
        self.notice_surroundings(input);
        let mut overlay = self.apply_micro();
        if !self.turn.background {
            self.apply_petting(input, guard, &mut overlay);
        }
        if let Some(other) = self.turn.partner.filter(|_| self.action.is_rest()) {
            self.face(other.x);
        }
        self.output(input, guard, overlay)
    }

    fn scale(&self) -> f32 {
        self.config.size_px / REFERENCE_SIZE_PX
    }

    fn footprint(&self) -> Footprint {
        Footprint {
            half_width: self.config.size_px / 2.0,
            height: self.config.size_px,
        }
    }

    fn center(&self) -> Point {
        Point::new(self.position.x, self.position.y - self.config.size_px / 2.0)
    }

    fn bounds(&self) -> Rect {
        let size = self.config.size_px;
        Rect::new(
            self.position.x - size / 2.0,
            self.position.y - size,
            size,
            size,
        )
    }

    fn allowed_displays(&self) -> &[DisplayInfo] {
        self.allowed_on(&self.displays)
    }

    fn allowed_on<'a>(&self, displays: &'a [DisplayInfo]) -> &'a [DisplayInfo] {
        self.config
            .pinned_display_id
            .as_deref()
            .and_then(|id| display_by_id(displays, id))
            .map_or(displays, std::slice::from_ref)
    }

    fn clamp(&self, point: Point) -> Point {
        clamp_to_work_areas(self.allowed_displays(), point, self.footprint())
            .map_or(point, |p| p.position)
    }

    fn area_at(&self, position: Point) -> Rect {
        self.area_on(position, &self.displays)
    }

    fn area_on(&self, position: Point, displays: &[DisplayInfo]) -> Rect {
        let size = self.config.size_px;
        let body = Rect::new(position.x - size / 2.0, position.y - size, size, size);
        display_for_rect(self.allowed_on(displays), &body)
            .map_or(Rect::new(0.0, 0.0, size, size), |d| d.work_area)
    }

    fn finished(&self) -> bool {
        self.hold.is_none() && self.now_ms >= self.ends_ms
    }

    fn current_priority(&self) -> InterruptPriority {
        if self.finished() {
            InterruptPriority::Autonomous
        } else {
            self.priority
        }
    }

    fn asleep(&self) -> bool {
        match &self.hold {
            Some(hold) => hold.asleep,
            None => self.action == ActionKind::Sleep,
        }
    }

    fn phase(&self) -> f32 {
        if let Some(t) = self.inspection_phase() {
            return t;
        }
        if self.action.is_rest() && self.scene.contact.is_none() {
            return self
                .micro
                .phase(self.now_ms, self.variation != MotionVariant::Regular);
        }
        if self.action.is_stride_locked() && (self.motion.is_some() || self.following) {
            return self.stride_phase;
        }
        let elapsed = self.now_ms.saturating_sub(self.started_ms);
        let duration = self.ends_ms.saturating_sub(self.started_ms);
        if duration == 0 {
            0.0
        } else if duration > 60_000 {
            (elapsed % 2_000) as f32 / 2_000.0
        } else {
            (elapsed as f32 / duration as f32).clamp(0.0, 1.0)
        }
    }

    fn close_spending(&mut self) {
        if let Some(start) = self.spending_since.take() {
            if self.action == ActionKind::Stretch {
                self.micro_budget.record(start, self.now_ms);
            } else {
                self.move_budget.record(start, self.now_ms);
            }
        }
    }

    fn stop_micro(&mut self) {
        if let Some((start, end)) = self.micro.stop(self.now_ms) {
            self.micro_budget.record(start, end);
        }
    }

    fn begin(&mut self, step: Step) {
        self.close_spending();
        self.stop_micro();
        self.blend_from = Some((self.shown, self.now_ms));
        self.variation = if self.config.reduced_motion {
            MotionVariant::Regular
        } else {
            self.repertoire.travel(
                self.config.species,
                step.action,
                step.priority == InterruptPriority::Lure,
                circadian_bias(self.local_hour).slow_walk > 0.0,
            )
        };
        if step.action.is_stride_locked() && !self.action.is_stride_locked() {
            self.stride_phase = 0.0;
        }
        if !self.config.reduced_motion {
            match step.action {
                ActionKind::Jump => self.secondary.kick_takeoff(),
                ActionKind::Land => self.secondary.kick_land(1.0),
                ActionKind::Splat => self.secondary.kick_land(1.4),
                ActionKind::PawTap => self.secondary.kick_tap(),
                _ => {}
            }
        }
        match step.action {
            ActionKind::Land | ActionKind::Splat => self.cue_sound(SoundCue::Land),
            ActionKind::PawTap => self.cue_sound(SoundCue::PawTap(self.config.species)),
            _ => {}
        }
        self.action = step.action;
        self.priority = step.priority;
        self.started_ms = self.now_ms;
        self.ends_ms = self.now_ms.saturating_add(step.duration_ms);
        self.following = false;
        self.motion = step.to.map(|to| Motion {
            from: self.position,
            to,
            arc_px: step.arc_px,
        });
        if let Some(to) = step.to {
            self.face(to.x);
        }
        if self.action == ActionKind::Sit {
            self.start_inspection();
        }
        let budgeted = step.action.is_movement() || step.action == ActionKind::Stretch;
        if step.priority == InterruptPriority::Autonomous && budgeted {
            self.spending_since = Some(self.now_ms);
        }
    }

    fn force(&mut self, steps: Vec<Step>) {
        let mut steps = VecDeque::from(steps);
        if let Some(first) = steps.pop_front() {
            if self.scene.contact.is_some() {
                self.detach();
            }
            self.scene.focus = None;
            self.turn.partner = None;
            self.queue = steps;
            self.perch_wanted = false;
            self.begin(first);
        }
    }

    fn run(&mut self, steps: Vec<Step>) -> bool {
        let allowed = steps
            .first()
            .is_some_and(|first| first.priority >= self.current_priority());
        if allowed {
            self.force(steps);
        }
        allowed
    }

    fn face(&mut self, x: f32) {
        let next = if x > self.position.x + 0.5 {
            Some(Facing::Right)
        } else if x < self.position.x - 0.5 {
            Some(Facing::Left)
        } else {
            None
        };
        if let Some(next) = next {
            if next != self.facing && !self.config.reduced_motion && !self.action.is_rest() {
                let dir = if next == Facing::Right { 1.0 } else { -1.0 };
                self.secondary.kick_turn(dir);
            }
            self.facing = next;
        }
    }

    fn face_cursor(&mut self) {
        if (self.cursor.x - self.position.x).abs() > self.config.size_px * 0.065 {
            self.face(self.cursor.x);
        }
    }

    fn speed_of(&self, action: ActionKind) -> f32 {
        let base = match action {
            ActionKind::Run => RUN_SPEED,
            ActionKind::Climb => CLIMB_SPEED,
            ActionKind::Stalk => STALK_SPEED,
            _ => WALK_SPEED,
        };
        base * self.scale()
    }

    fn travel(&self, action: ActionKind, priority: InterruptPriority, to: Point) -> Step {
        let mut speed = self.speed_of(action);
        if action == ActionKind::Walk && circadian_bias(self.local_hour).slow_walk > 0.0 {
            speed *= 0.6;
        }
        let duration_ms = (self.position.distance_to(to) / speed * 1000.0).ceil() as u64;
        Step {
            action,
            priority,
            duration_ms: duration_ms.max(1),
            to: Some(to),
            arc_px: 0.0,
        }
    }

    fn hurry(
        &self,
        action: ActionKind,
        priority: InterruptPriority,
        to: Point,
        low_ms: u64,
        high_ms: u64,
    ) -> Step {
        let ms = self.position.distance_to(to) / (URGENT_SPEED * self.scale()) * 1000.0;
        Step {
            action,
            priority,
            duration_ms: (ms.ceil() as u64).clamp(low_ms, high_ms),
            to: Some(to),
            arc_px: 0.0,
        }
    }

    fn fall_step(&self, from: Point, to: Point, priority: InterruptPriority) -> Step {
        let seconds = (2.0 * from.distance_to(to) / 2_500.0).sqrt();
        Step {
            action: ActionKind::Jump,
            priority,
            duration_ms: ((seconds * 1000.0) as u64).clamp(150, 900),
            to: Some(to),
            arc_px: 0.0,
        }
    }

    fn surface_approach_factor(&self, pos: Point) -> f32 {
        let floor = self.area_at(pos).bottom();
        let mut best = (floor - pos.y).abs();
        for s in self.surfaces.iter() {
            match s.kind {
                SurfaceKind::WindowTop | SurfaceKind::TaskbarOrDock | SurfaceKind::DesktopIcon => {
                    if (s.span_start - 16.0..=s.span_end + 16.0).contains(&pos.x) {
                        let dy = s.anchor_coord - pos.y;
                        if (-24.0..=64.0).contains(&dy) {
                            best = best.min(dy.abs());
                        }
                    }
                }
                SurfaceKind::WindowLeft | SurfaceKind::WindowRight => {
                    if (s.span_start..=s.span_end).contains(&pos.y) {
                        let dx = (s.anchor_coord - pos.x).abs();
                        if dx <= 44.0 {
                            best = best.min(dx);
                        }
                    }
                }
                SurfaceKind::WindowBottom => {
                    if (s.span_start..=s.span_end).contains(&pos.x) {
                        let dy = (pos.y - self.config.size_px * 0.85 - s.anchor_coord).abs();
                        if dy <= 44.0 {
                            best = best.min(dy);
                        }
                    }
                }
                SurfaceKind::ScreenEdge => {}
            }
        }
        (1.0 - ((best - 10.0).max(0.0) / 54.0)).clamp(0.0, 1.0)
    }

    fn surface_below(&self, from: Point) -> (Point, Option<u64>) {
        let floor = self.area_at(from).bottom();
        let ledge = self
            .surfaces
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    SurfaceKind::WindowTop | SurfaceKind::TaskbarOrDock | SurfaceKind::DesktopIcon
                ) && (s.window_id.is_none() || !self.turn.window_busy)
            })
            .filter(|s| (s.span_start..=s.span_end).contains(&from.x))
            .filter(|s| s.anchor_coord >= from.y - 1.0 && s.anchor_coord < floor)
            .min_by(|a, b| a.anchor_coord.total_cmp(&b.anchor_coord));
        let landing = self.clamp(Point::new(from.x, ledge.map_or(floor, |s| s.anchor_coord)));
        let window = ledge
            .filter(|s| (landing.y - s.anchor_coord).abs() <= 1.0)
            .and_then(|s| s.window_id);
        (landing, window)
    }

    fn snap_drop_ledge(&self, from: Point) -> Option<(Point, Option<u64>)> {
        const DROP_SNAP_PX: f32 = 36.0;
        let ledge = self
            .surfaces
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    SurfaceKind::WindowTop | SurfaceKind::TaskbarOrDock | SurfaceKind::DesktopIcon
                ) && (s.window_id.is_none() || !self.turn.window_busy)
            })
            .filter(|s| (s.span_start - 12.0..=s.span_end + 12.0).contains(&from.x))
            .filter(|s| (s.anchor_coord - from.y).abs() <= DROP_SNAP_PX)
            .min_by(|a, b| {
                (a.anchor_coord - from.y)
                    .abs()
                    .total_cmp(&(b.anchor_coord - from.y).abs())
            })?;
        let inset = (self.config.size_px * 0.18).min((ledge.span_end - ledge.span_start) * 0.45);
        let x = from
            .x
            .clamp(ledge.span_start + inset, ledge.span_end - inset);
        if let Some(id) = ledge.window_id {
            let window = self.windows.iter().find(|w| w.id == id)?;
            let (seat, _) = self.fit_perch(window.bounds, x, window.is_box)?;
            return Some((seat, Some(id)));
        }
        let landed = self.clamp(Point::new(x, ledge.anchor_coord));
        ((landed.y - ledge.anchor_coord).abs() <= 2.0).then_some((landed, None))
    }

    fn try_snap_drop_contact(&mut self, from: Point) -> bool {
        const EDGE_CLING_PX: f32 = 28.0;
        if self.turn.window_busy {
            return false;
        }
        let size = self.config.size_px;
        let side = self
            .surfaces
            .iter()
            .filter(|s| {
                matches!(s.kind, SurfaceKind::WindowLeft | SurfaceKind::WindowRight)
                    && s.headroom_px >= size * 0.92
                    && (s.span_start..=s.span_end).contains(&from.y)
                    && (s.anchor_coord - from.x).abs() <= EDGE_CLING_PX
            })
            .min_by(|a, b| {
                (a.anchor_coord - from.x)
                    .abs()
                    .total_cmp(&(b.anchor_coord - from.x).abs())
            })
            .cloned();
        if let Some(edge) = side {
            if let Some(window) = edge
                .window_id
                .and_then(|id| self.windows.iter().find(|w| w.id == id))
                .cloned()
            {
                let low = edge.span_start + size;
                if low <= edge.span_end {
                    let sign = if edge.kind == SurfaceKind::WindowLeft {
                        -1.0
                    } else {
                        1.0
                    };
                    let target = Point::new(
                        edge.anchor_coord + sign * size * 0.40,
                        from.y.clamp(low, edge.span_end),
                    );
                    if self.clamp(target) == target {
                        self.position = target;
                        self.detach();
                        self.force(vec![Step::still(
                            ActionKind::Stand,
                            InterruptPriority::Summon,
                            3_000,
                        )]);
                        self.attach(Perch::from_window(&window));
                        self.scene.contact = Some(edge.kind);
                        return true;
                    }
                }
            }
        }
        let bottom = self
            .surfaces
            .iter()
            .filter(|s| {
                s.kind == SurfaceKind::WindowBottom
                    && s.headroom_px >= size * 0.92
                    && (s.span_start..=s.span_end).contains(&from.x)
                    && (from.y - size * 0.81 - s.anchor_coord).abs() <= EDGE_CLING_PX
            })
            .min_by(|a, b| {
                (from.y - size * 0.81 - a.anchor_coord)
                    .abs()
                    .total_cmp(&(from.y - size * 0.81 - b.anchor_coord).abs())
            })
            .cloned();
        if let Some(edge) = bottom {
            if let Some(window) = edge
                .window_id
                .and_then(|id| self.windows.iter().find(|w| w.id == id))
                .cloned()
            {
                let low = edge.span_start + size * 0.45;
                let high = edge.span_end - size * 0.45;
                let distance = (size * 1.20).min((high - low).max(0.0));
                if high > low {
                    let y = edge.anchor_coord + size * 0.81;
                    let dir = if from.x <= (low + high) * 0.5 {
                        1.0
                    } else {
                        -1.0
                    };
                    let x = if dir > 0.0 {
                        from.x.clamp(low, (high - distance).max(low))
                    } else {
                        from.x.clamp((low + distance).min(high), high)
                    };
                    let start = Point::new(x, y);
                    let end = Point::new(x + dir * distance, y);
                    if self.clamp(start) == start && self.clamp(end) == end {
                        self.position = start;
                        self.detach();
                        self.force(vec![Step {
                            to: (distance > 8.0).then_some(end),
                            ..Step::still(ActionKind::Hang, InterruptPriority::Summon, 2_880)
                        }]);
                        self.attach(Perch::from_window(&window));
                        self.scene.contact = Some(SurfaceKind::WindowBottom);
                        return true;
                    }
                }
            }
        }
        false
    }

    fn land_on(&mut self, window_id: Option<u64>) {
        let window = window_id.and_then(|id| self.windows.iter().find(|w| w.id == id));
        if let Some(window) = window {
            let perch = Perch::from_window(window);
            self.attach(perch);
        }
    }

    fn landing_steps(
        &mut self,
        from: Point,
        to: Point,
        then: InterruptPriority,
        rest: Step,
    ) -> Vec<Step> {
        let mut steps = vec![self.fall_step(from, to, then)];
        let high = to.y - from.y > self.config.size_px * 2.0;
        if high && self.rng.chance(0.3) {
            steps.push(Step::still(ActionKind::Splat, then, 1_200));
        } else {
            steps.push(Step::still(ActionKind::Land, then, 250));
        }
        steps.push(rest);
        steps
    }

    fn stand(ms: u64) -> Step {
        Step::still(ActionKind::Stand, InterruptPriority::Autonomous, ms)
    }

    fn attach(&mut self, perch: Perch) {
        self.scene.interior = false;
        self.requests
            .push(ShellRequest::WatchWindow(perch.window_id));
        self.perch = Some(perch);
        self.shakes.clear();
    }

    fn detach(&mut self) {
        self.scene.contact = None;
        self.scene.interior = false;
        if self.perch.take().is_some() {
            self.requests.push(ShellRequest::UnwatchWindow);
        }
    }

    fn track_cursor(&mut self, cursor: Point) {
        if cursor.distance_to(self.cursor) > 2.0 {
            self.cursor_moved_ms = self.now_ms;
        }
        self.cursor = cursor;
        self.cursor_history.push_back((self.now_ms, cursor));
        while self.cursor_history.len() > 1
            && self
                .cursor_history
                .front()
                .is_some_and(|&(then, _)| self.now_ms - then > SPEED_WINDOW_MS)
        {
            self.cursor_history.pop_front();
        }
    }

    fn cursor_speed(&self) -> f32 {
        self.cursor_history
            .front()
            .filter(|&&(then, _)| self.now_ms > then)
            .map_or(0.0, |&(then, from)| {
                self.cursor.distance_to(from) * 1000.0 / (self.now_ms - then) as f32
            })
    }

    fn apply_displays(&mut self, input: &PetInput) -> bool {
        let Some(displays) = &input.displays_changed else {
            return false;
        };
        self.displays = displays.clone();
        self.detach();
        self.surfaces = Arc::default();
        self.press = None;
        if self.hold.is_some() {
            self.release(true);
            return true;
        }
        self.position = self.clamp(self.position);
        self.motion = None;
        if !self.hidden {
            self.force(vec![Self::stand(1_000)]);
        }
        self.requests.push(ShellRequest::QueryWindowList);
        true
    }

    fn apply_visibility(&mut self, input: &PetInput) {
        let mut actions = Vec::new();
        match &input.fullscreen {
            Some(FullscreenSignal::Native(active)) => {
                actions.extend(self.fullscreen.on_native_fullscreen_changed(*active));
            }
            Some(FullscreenSignal::Windows(signal)) => {
                actions.extend(self.fullscreen.on_windows_fullscreen_signal(*signal));
            }
            Some(FullscreenSignal::Borderless {
                windows,
                menu_bar_visible,
            }) => actions.extend(self.fullscreen.evaluate_borderless_fullscreen(
                windows,
                &self.displays,
                *menu_bar_visible,
            )),
            Some(FullscreenSignal::SingleWindow { window_id, bounds }) => actions.extend(
                self.fullscreen
                    .on_single_window_geometry(*window_id, *bounds, &self.displays),
            ),
            None => {}
        }
        for command in &input.commands {
            if let PetCommand::HideFor(duration) = command {
                if *duration != Some(0) {
                    self.summon_pending = false;
                }
                let until = duration.map(|ms| self.now_ms.saturating_add(ms));
                actions.extend(self.fullscreen.start_timed_hide(until));
            }
        }
        if input.hide {
            self.summon_pending = false;
            actions.extend(self.fullscreen.start_timed_hide(None));
        }
        if input.summon {
            actions.extend(self.fullscreen.end_timed_hide());
        }
        actions.extend(self.fullscreen.on_clock(self.now_ms));
        for action in actions {
            match action {
                FullscreenAction::PollSingleWindow {
                    window_id,
                    interval_ms,
                } => self.requests.push(ShellRequest::PollFullscreenWindow {
                    window_id,
                    interval_ms,
                }),
                FullscreenAction::StopPolling => {
                    self.requests.push(ShellRequest::StopFullscreenPoll);
                }
                FullscreenAction::Hide | FullscreenAction::Show => {}
            }
        }
        let hidden = self.fullscreen.is_hidden();
        self.summon_pending |= input.summon;
        if hidden && !self.hidden {
            if self.scene.contact.is_some() {
                self.position.y = self.area_at(self.position).bottom();
            }
            self.scene.forget_hover();
            if self.hold.take().is_some() {
                self.requests.push(ShellRequest::ClearStuckHold);
            }
            self.lure.reset();
            self.force(vec![Step::still(
                ActionKind::Stand,
                InterruptPriority::Hide,
                FOREVER_MS,
            )]);
        }
        let shown_again = !hidden && self.hidden;
        self.hidden = hidden;
        if shown_again {
            self.position = self.clamp(self.position);
            self.force(vec![Self::stand(1_000)]);
        }
    }

    fn begin_settle(&mut self) {
        if self.hold.take().is_some() {
            self.requests.push(ShellRequest::ClearStuckHold);
        }
        self.press = None;
        self.scene.forget_hover();
        self.settle_until_ms = Some(self.now_ms + SETTLE_MS);
        self.force(vec![Self::stand(SETTLE_MS)]);
    }

    fn apply_settle(&mut self) -> bool {
        match self.settle_until_ms {
            Some(until) if self.now_ms < until => true,
            Some(_) => {
                self.settle_until_ms = None;
                self.position = self.clamp(self.position);
                self.detach();
                self.requests.push(ShellRequest::QueryWindowList);
                self.force(vec![Self::stand(1_000)]);
                false
            }
            None => false,
        }
    }

    fn advance(&mut self, input: &PetInput, dt_ms: u64) {
        if self.following && self.turn.background {
            self.abandon();
        } else if self.following {
            self.follow(input, dt_ms);
        }
        if let Some(motion) = self.motion {
            let duration = self.ends_ms.saturating_sub(self.started_ms).max(1);
            let t = (self.now_ms.saturating_sub(self.started_ms) as f32 / duration as f32).min(1.0);
            let (t, ramp) = if self.variation == MotionVariant::Spring {
                let push = self.variation.takeoff(self.config.species);
                (((t - push) / (1.0 - push)).max(0.0), 0.14)
            } else if matches!(
                self.action,
                ActionKind::Run | ActionKind::Walk | ActionKind::Stalk
            ) {
                (t, (100.0 / duration as f32).min(0.18))
            } else {
                (t, 0.0)
            };
            // Only ease the ends. A ledge jump starts with planted paws.
            let edge = t.min(1.0 - t);
            let travel = if edge < ramp {
                edge * edge / (2.0 * ramp)
            } else {
                edge - ramp * 0.5
            };
            let travel = travel / (1.0 - ramp);
            let t = if ramp == 0.0 {
                t
            } else if t < 0.5 {
                travel
            } else {
                1.0 - travel
            };
            let next = motion.at(t);
            let blocked = self.guard.is_typing(self.now_ms)
                && input.active_window.is_some_and(|window| {
                    inside_window_interior(next, &window)
                        && !inside_window_interior(self.position, &window)
                });
            if blocked {
                self.motion = None;
                self.queue.clear();
                self.ends_ms = self.now_ms;
            } else {
                self.move_to(next);
            }
        }
        if self.finished() {
            self.finish();
        }
    }

    fn move_to(&mut self, next: Point) {
        if self.action.is_stride_locked() {
            let stride = self.variation.stride(self.profile, self.action);
            let advanced = self.stride_phase * stride + self.position.distance_to(next);
            self.stride_phase = stride_phase_for_distance(advanced, stride);
        }
        self.position = next;
    }

    fn finish(&mut self) {
        self.close_spending();
        self.stats.after(self.action);
        self.motion = None;
        self.following = false;
        if let Some(perch) = self.perch.as_ref().filter(|_| self.scene.contact.is_none()) {
            if let Some((seat, true)) = self.fit_perch(perch.bounds, self.position.x, perch.is_box)
            {
                self.position = seat;
                self.rest_on_edge(true);
                return;
            }
        }
        if let Some(mut step) = self.queue.pop_front() {
            if let Some(to) = step.to {
                if step.action == ActionKind::Run && step.duration_ms == 0 {
                    step = self.hurry(step.action, step.priority, to, 300, 2_000);
                }
            }
            self.begin(step);
        } else if self.scene.interior || self.scene.contact.is_some() {
            self.drop_from_window(Vec::new(), ActionKind::Land);
        } else if std::mem::take(&mut self.perch_wanted) {
            self.hop();
        } else {
            self.decide();
        }
    }

    fn hop(&mut self) {
        let reach = self.rng.range_f32(60.0, 160.0) * self.scale();
        let to = self.wander_target(reach);
        if !self.room_at(to) {
            self.force(vec![Self::stand(1_000)]);
            return;
        }
        let steps = self.jump_steps(to, 450);
        self.force(steps);
    }

    fn jump_steps(&self, to: Point, duration_ms: u64) -> Vec<Step> {
        let priority = InterruptPriority::Autonomous;
        vec![
            Step {
                action: ActionKind::Jump,
                priority,
                duration_ms,
                to: Some(to),
                arc_px: self.config.size_px * 0.2,
            },
            Step::still(ActionKind::Land, priority, 250),
        ]
    }

    fn wander_target(&mut self, reach: f32) -> Point {
        let half = self.config.size_px / 2.0;
        let area = self.area_at(self.position);
        let (low, high) = match &self.perch {
            Some(perch) => (
                (perch.bounds.left() + half / 2.0).max(area.left() + half),
                (perch.bounds.right() - half / 2.0).min(area.right() - half),
            ),
            None => (area.left() + half, area.right() - half),
        };
        let direction = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
        let mut x = self.position.x + direction * reach;
        if !(low..=high).contains(&x) {
            x = self.position.x - direction * reach;
        }
        let x = x.clamp(low, high.max(low));
        let mut y = self.position.y;
        if self.perch.is_none() {
            y = match self.config.activity_range {
                ActivityRange::Free => y + self.rng.range_f32(-150.0, 150.0),
                _ => area.bottom(),
            };
        }
        let candidate = |x| {
            let point = Point::new(x, y);
            if self.perch.is_none() {
                self.clamp(point)
            } else {
                point
            }
        };
        let mut best = candidate(x);
        let mut space = self.clearance(best);
        let size = self.config.size_px;
        if space >= size * 0.75 {
            return best;
        }
        for part in (1..=10).rev() {
            let dx = reach * part as f32 / 10.;
            for offset in [dx, -dx] {
                let next = candidate((self.position.x + offset).clamp(low, high.max(low)));
                let available = self.clearance(next);
                if available > space && self.position.distance_to(next) >= size * 0.1 {
                    best = next;
                    space = available;
                    if space >= size * 0.75 {
                        return best;
                    }
                }
            }
        }
        best
    }

    fn plan(&mut self, kind: ActionKind) -> Vec<Step> {
        use ActionKind::*;
        let priority = InterruptPriority::Autonomous;
        let night = circadian_bias(self.local_hour).sleepy > 0.0;
        let scale = self.scale();
        match kind {
            Walk | Run => {
                let (low, high) = if kind == Walk {
                    (60.0, 400.0)
                } else {
                    (200.0, 600.0)
                };
                let reach = self.rng.range_f32(low, high) * scale;
                let to = self.wander_target(reach);
                vec![self.travel(kind, priority, to)]
            }
            Jump => {
                let reach = self.rng.range_f32(60.0, 160.0) * scale;
                let to = self.wander_target(reach);
                self.jump_steps(to, 450)
            }
            Climb => self.climb_plan(),
            Sleep if night => vec![Step::still(
                kind,
                priority,
                self.rng.range_ms(120_000, 600_000),
            )],
            Sleep => vec![Step::still(
                kind,
                priority,
                self.rng.range_ms(60_000, 240_000),
            )],
            Stretch => vec![Step::still(kind, priority, 1_500)],
            _ => {
                let (low, high) = match kind {
                    Sit => (10_000, 40_000),
                    Loaf => (20_000, 60_000),
                    DangleLegs => (8_000, 20_000),
                    Hang => (5_000, 12_000),
                    Peek => (4_000, 8_000),
                    LookAt => (2_000, 4_000),
                    _ => (4_000, 10_000),
                };
                vec![Step::still(kind, priority, self.rng.range_ms(low, high))]
            }
        }
    }

    fn climb_plan(&mut self) -> Vec<Step> {
        let priority = InterruptPriority::Autonomous;
        let half = self.config.size_px / 2.0;
        let area = self.area_at(self.position);
        let wall = if self.position.x < area.center().x {
            area.left() + half
        } else {
            area.right() - half
        };
        let foot = Point::new(wall, self.position.y);
        let height = self.rng.range_f32(80.0, 200.0) * self.scale();
        let top = self.clamp(Point::new(wall, foot.y - height));
        let mut steps = Vec::new();
        if (self.position.x - wall).abs() > EDGE_REACH_PX {
            steps.push(self.travel(ActionKind::Walk, priority, foot));
        }
        let climb_ms = (foot.distance_to(top) / self.speed_of(ActionKind::Climb) * 1000.0) as u64;
        steps.push(Step {
            action: ActionKind::Climb,
            priority,
            duration_ms: climb_ms.max(1),
            to: Some(top),
            arc_px: 0.0,
        });
        steps.push(Step::still(
            ActionKind::Hang,
            priority,
            self.rng.range_ms(3_000, 6_000),
        ));
        steps.push(self.fall_step(top, foot, priority));
        steps.push(Step::still(ActionKind::Land, priority, 250));
        steps
    }

    fn weights(&self) -> Vec<(ActionKind, f32)> {
        use ActionKind::*;
        let bias = circadian_bias(self.local_hour);
        let stats = &self.stats;
        let drowsy = 1.0 - 0.7 * bias.sleepy;
        let still = if self.config.reduced_motion { 0.3 } else { 1.0 };
        let awake = if bias.playful > 0.0 { 0.4 } else { 1.0 };
        let after_sleep = if self.action == Sleep { 1.0 } else { 0.0 };
        let mut walk = (0.8 + stats.curiosity) * (1.0 + bias.slow_walk);
        let mut run = 0.2 + 0.5 * stats.playfulness + 2.5 * bias.playful;
        // The top-three filter otherwise starves daytime runs. Reassign
        // some of the walk score without increasing the movement budget.
        if bias == CircadianBias::default()
            && self.walks_since_run > 0
            && self.last_autonomous != Some(Walk)
            && !self.config.is_power_saving()
            && self.config.activity_range != ActivityRange::Quiet
            && self.config.effective_liveliness() != Liveliness::Quiet
        {
            let share = if self.walks_since_run == 1 {
                stats.playfulness
            } else {
                1.0
            };
            let shift = (walk - run) * share;
            walk -= shift;
            run += shift;
        }
        let explore = self.can_explore() && self.last_autonomous != Some(Jump);
        let jump = (0.2 + 0.4 * stats.playfulness + 2.0 * bias.playful) * drowsy * still;
        let mut weights = vec![
            (Sit, 1.0 + stats.comfort),
            (Loaf, 0.6 + 0.5 * stats.comfort),
            (Stand, 0.4),
            (
                Sleep,
                (0.25 + 0.6 * (1.0 - stats.energy)) * awake + 4.0 * bias.sleepy,
            ),
            (Stretch, 0.15 + 3.0 * bias.stretch + after_sleep),
            (LookAt, 0.2 + 0.5 * stats.curiosity),
            (Walk, if explore { 0.0 } else { walk * drowsy * still }),
            (Run, run * drowsy * still),
            (
                Jump,
                if explore {
                    jump.max(walk * drowsy * still)
                } else {
                    jump
                },
            ),
        ];
        let ledge = self.perch.is_some() || self.config.activity_range != ActivityRange::Free;
        if ledge {
            weights.push((
                DangleLegs,
                0.4 + 0.6 * stats.playfulness + 2.0 * bias.playful,
            ));
            weights.push((Peek, 0.2 + 0.4 * stats.curiosity));
        }
        if self.perch.is_some() {
            weights.push((Hang, 0.2 + 0.4 * stats.curiosity));
        } else if self.last_autonomous != Some(Walk) {
            weights.push((Climb, (0.15 + 0.3 * stats.curiosity) * drowsy * still));
        }
        weights
    }

    fn affordable(&mut self, steps: &[Step]) -> bool {
        let moving: u64 = steps
            .iter()
            .filter(|s| s.action.is_movement())
            .map(|s| s.duration_ms + BUDGET_MARGIN_MS)
            .sum();
        let stretching: u64 = steps
            .iter()
            .filter(|s| s.action == ActionKind::Stretch)
            .map(|s| s.duration_ms + BUDGET_MARGIN_MS)
            .sum();
        let ratio = self.config.autonomous_budget_ratio();
        let spent = self
            .spending_since
            .map_or(0, |start| self.now_ms.saturating_sub(start));
        (moving == 0 || self.move_budget.allows(self.now_ms, moving + spent, ratio))
            && (stretching == 0 || self.micro_budget.allows(self.now_ms, stretching, ratio))
    }

    fn decide(&mut self) {
        let mut scored: Vec<(ActionKind, f32)> = self
            .weights()
            .into_iter()
            .filter(|&(kind, _)| {
                if self.turn.wait && (kind.is_movement() || kind == ActionKind::Hang)
                    || self.turn.window_busy && kind == ActionKind::Jump
                {
                    return false;
                }
                let repeatable = matches!(kind, ActionKind::Sleep | ActionKind::Sit);
                repeatable || self.last_autonomous != Some(kind)
            })
            .map(|(kind, weight)| (kind, weight * self.rng.range_f32(0.5, 1.5)))
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut options = Vec::new();
        for (kind, score) in scored {
            let steps = self.plan(kind);
            if steps
                .iter()
                .rev()
                .find_map(|step| step.to)
                .is_some_and(|to| !self.room_at(to))
            {
                continue;
            }
            if self.affordable(&steps) {
                options.push((kind, score, steps));
            }
            if options.len() == 3 {
                break;
            }
        }
        let total: f32 = options.iter().map(|o| o.1).sum();
        let mut pick = self.rng.range_f32(0.0, total);
        let index = options
            .iter()
            .position(|o| {
                pick -= o.1;
                pick <= 0.0
            })
            .unwrap_or(0);
        if index >= options.len() {
            self.force(vec![Self::stand(5_000)]);
            return;
        }
        let (kind, _, steps) = options.swap_remove(index);
        self.last_autonomous = Some(kind);
        match kind {
            ActionKind::Walk => self.walks_since_run = self.walks_since_run.saturating_add(1),
            ActionKind::Run => self.walks_since_run = 0,
            _ => {}
        }
        self.decision = Some(kind);
        if kind == ActionKind::Jump {
            self.scene.last_jump = self.now_ms;
            self.requests.push(ShellRequest::QueryWindowList);
            self.force(vec![Self::stand(500)]);
            self.perch_wanted = true;
        } else {
            self.force(steps);
        }
    }

    fn apply_pointer(
        &mut self,
        input: &PetInput,
        topology_changed: bool,
        just_pressed: bool,
    ) -> GuardDecision {
        if self.click_through || input.input_lost || topology_changed {
            return GuardDecision::default();
        }
        let bounds = self.bounds();
        let over = bounds.contains(input.cursor);
        let sampled = input.primary_down
            && self.press.is_none()
            && self.hold.is_none()
            && !input.events.contains(&InputEvent::PrimaryDown);
        let mut passed = sampled && just_pressed;
        let frame = GuardFrame {
            now_ms: self.now_ms,
            over_pet: over && !sampled,
            modifier_down: input.shift_down,
            modifier_override_enabled: self.config.modifier_override_enabled,
            direct_grab: self.config.direct_grab,
            touching_pet: self.press.is_some() || self.hold.is_some(),
            hidden: false,
            topology_changed,
        };
        let decision = self.guard.evaluate(frame);
        for event in &input.events {
            let primary = *event == InputEvent::PrimaryDown;
            if !(primary || *event == InputEvent::SecondaryDown) || self.hold.is_some() {
                continue;
            }
            if !primary {
                self.guard.last_tap = None;
            }
            if decision.input_window_enabled && over {
                if primary {
                    self.press = Some(Press {
                        at: self.now_ms,
                        origin: input.cursor,
                        zone: hit_test_grab_zone(
                            Point::new(input.cursor.x - bounds.x, input.cursor.y - bounds.y),
                            self.config.size_px,
                            self.shown_facing,
                            &self.profile,
                        ),
                    });
                }
                continue;
            }
            self.guard.note_click(self.now_ms);
            passed |= primary;
        }
        if sampled {
            self.guard.note_click(self.now_ms);
        }
        if passed && over {
            let area = self.area_at(self.position);
            if let Some(to) = self.guard.passthrough_click(
                self.now_ms,
                input.cursor,
                self.position,
                self.config.size_px,
                area,
            ) {
                let away = self.hurry(ActionKind::Walk, InterruptPriority::Summon, to, 300, 600);
                let rest = Step::still(ActionKind::Sit, InterruptPriority::Autonomous, 5_000);
                if self.run(vec![away, rest]) {
                    self.detach();
                }
            }
        }
        self.apply_press(input);
        self.guard.evaluate(GuardFrame {
            touching_pet: self.press.is_some() || self.hold.is_some(),
            ..frame
        })
    }

    fn apply_press(&mut self, input: &PetInput) {
        let Some(press) = self.press else {
            return;
        };
        let released = !input.primary_down || input.input_lost;
        let moved = input.cursor.distance_to(press.origin);
        match classify_gesture(true, released, moved) {
            Gesture::Lift if !input.input_lost => {
                self.press = None;
                self.guard.last_tap = None;
                self.lift(press.zone);
            }
            Gesture::Poke => {
                self.press = None;
                let previous = self.guard.last_tap.take();
                let quick = self.now_ms - press.at <= TAP_WINDOW_MS
                    && input.events.contains(&InputEvent::PrimaryUp)
                    && !self.config.reduced_motion;
                let paired = quick
                    && self.action == ActionKind::LookAt
                    && previous.is_some_and(|(at, point)| {
                        self.now_ms - at <= TAP_WINDOW_MS
                            && press.origin.distance_to(point) <= TAP_DISTANCE_PX
                    });
                if paired {
                    self.run(vec![Step::still(
                        ActionKind::PawTap,
                        InterruptPriority::Summon,
                        700,
                    )]);
                } else if self.run(vec![Step::still(
                    ActionKind::LookAt,
                    InterruptPriority::Lure,
                    800,
                )]) && quick
                {
                    self.guard.last_tap = Some((self.now_ms, press.origin));
                }
            }
            Gesture::Pending => {}
            Gesture::Lift | Gesture::Pet => self.press = None,
        }
    }

    fn lift(&mut self, zone: GrabZone) {
        if zone == GrabZone::Tail {
            let back = Step::still(ActionKind::Startle, InterruptPriority::FallStartle, 600);
            if self.run(vec![back]) {
                self.facing = match self.facing {
                    Facing::Left => Facing::Right,
                    Facing::Right => Facing::Left,
                };
            }
            return;
        }
        self.begin_hold(zone, 0);
        if self.hold.as_ref().is_some_and(|h| !h.asleep) {
            self.cue_sound(SoundCue::Grab(self.config.species));
        }
        self.force(vec![Step::still(
            ActionKind::GrabStart,
            InterruptPriority::Hold,
            FOREVER_MS,
        )]);
    }

    fn begin_hold(&mut self, zone: GrabZone, held_ms: u64) {
        let asleep = self.asleep() && zone == GrabZone::Bottom;
        self.detach();
        self.lure.reset();
        let cursor = self.cursor;
        let mut physics = HoldPhysics::new(zone, &self.profile, self.now_ms, cursor, self.position);
        physics.backdate(held_ms);
        self.hold = Some(HoldSession { physics, asleep });
        self.requests.push(ShellRequest::QueryWindowList);
    }

    fn apply_hold(&mut self, input: &PetInput) {
        let preview_pos = self.hold.as_ref().map(|h| {
            let pose = h.physics.pose();
            Point::new(
                pose.position.x + (input.cursor.x - self.cursor.x),
                pose.position.y + (input.cursor.y - self.cursor.y),
            )
        });
        let approach = preview_pos.map_or(0.0, |pos| self.surface_approach_factor(pos));
        let Some(hold) = self.hold.as_mut() else {
            return;
        };
        let up = input.events.contains(&InputEvent::PrimaryUp);
        if up || !input.primary_down || input.input_lost {
            self.release(input.input_lost || !up);
            return;
        }
        hold.physics.set_approach_ledge(approach);
        let pose = hold.physics.update(self.now_ms, input.cursor);
        let zone = hold.physics.zone();
        let held_ms = hold.physics.held_ms();
        let milestone = hold_milestone(zone, held_ms);
        hold.asleep |= milestone == HoldMilestone::Asleep;
        self.position = pose.position;
        match zone {
            GrabZone::Bottom => self.stats.comfort = (self.stats.comfort + 0.0002).min(1.0),
            GrabZone::Scruff => self.stats.comfort = (self.stats.comfort - 0.0002).max(0.0),
            _ => {}
        }
        if milestone == HoldMilestone::Escape {
            let cursor = input.cursor;
            self.release(false);
            self.queue_evade(cursor);
            return;
        }
        let action = match milestone {
            _ if held_ms < u64::from(BLEND_MS) => ActionKind::GrabStart,
            HoldMilestone::Squirm | HoldMilestone::Kick | HoldMilestone::Wiggle => {
                ActionKind::Squirm
            }
            _ => zone.hold_action(),
        };
        if action != self.action {
            self.begin(Step::still(action, InterruptPriority::Hold, FOREVER_MS));
        }
    }

    fn release(&mut self, lost: bool) {
        let Some(hold) = self.hold.take() else {
            return;
        };
        if lost {
            self.requests.push(ShellRequest::ClearStuckHold);
        }
        let zone = hold.physics.zone();
        if zone == GrabZone::Scruff {
            self.scruff_grabs.push_back(self.now_ms);
            while self
                .scruff_grabs
                .front()
                .is_some_and(|&then| self.now_ms - then > SCRUFF_MEMORY_MS)
            {
                self.scruff_grabs.pop_front();
            }
            if self.scruff_grabs.len() >= 2 {
                self.avoid_until_ms = self.now_ms + self.rng.range_ms(60_000, 120_000);
            }
        }
        let release = hold
            .physics
            .release(self.allowed_displays(), self.footprint());
        self.position = release.from;
        self.priority = InterruptPriority::Autonomous;
        self.ends_ms = self.now_ms;
        self.requests.push(ShellRequest::QueryWindowList);
        let rest = Self::stand(4_000);
        if release.thrown && !lost && !hold.asleep {
            let mut steps = vec![Step {
                action: ActionKind::Fly,
                priority: InterruptPriority::Hold,
                duration_ms: 450,
                to: Some(release.landing),
                arc_px: self.config.size_px * 0.25,
            }];
            let (ground, ledge) = self.surface_below(release.landing);
            steps.extend(self.landing_steps(
                release.landing,
                ground,
                InterruptPriority::FallStartle,
                rest,
            ));
            self.force(steps);
            self.land_on(ledge);
            return;
        }
        if !lost {
            if let Some((to, ledge)) = self.snap_drop_ledge(release.from) {
                if hold.asleep {
                    self.position = to;
                    self.force(vec![Step::still(
                        ActionKind::Sleep,
                        InterruptPriority::Autonomous,
                        120_000,
                    )]);
                    self.land_on(ledge);
                    return;
                }
                let steps =
                    self.landing_steps(release.from, to, InterruptPriority::FallStartle, rest);
                self.force(steps);
                self.land_on(ledge);
                return;
            }
            if !hold.asleep && self.try_snap_drop_contact(release.from) {
                return;
            }
        }
        let (below, ledge) = self.surface_below(release.from);
        let to = if below.y - release.from.y <= SNAP_PX {
            below
        } else if self.config.activity_range == ActivityRange::Free {
            Point::new(release.from.x, (release.from.y + 40.0).min(below.y))
        } else {
            below
        };
        let ledge = ledge.filter(|_| (to.y - below.y).abs() < 0.5);
        if hold.asleep {
            self.position = to;
            self.force(vec![Step::still(
                ActionKind::Sleep,
                InterruptPriority::Autonomous,
                120_000,
            )]);
            self.land_on(ledge);
            return;
        }
        let steps = self.landing_steps(release.from, to, InterruptPriority::FallStartle, rest);
        self.force(steps);
        self.land_on(ledge);
    }

    fn evade_target(&self, cursor: Point) -> Point {
        let away = if self.position.x >= cursor.x {
            1.0
        } else {
            -1.0
        };
        let area = self.area_at(self.position);
        let target =
            |side: f32| self.clamp(Point::new(cursor.x + side * AVOID_TARGET_PX, area.bottom()));
        let preferred = target(away);
        if (preferred.x - cursor.x).abs() >= AVOID_PX {
            preferred
        } else {
            target(-away)
        }
    }

    fn queue_evade(&mut self, cursor: Point) {
        let mut evade = self.hurry(
            ActionKind::Run,
            InterruptPriority::Lure,
            self.evade_target(cursor),
            300,
            2_000,
        );
        evade.duration_ms = 0;
        let at = self.queue.len().saturating_sub(1);
        self.queue.insert(at, evade);
    }

    fn apply_commands(&mut self, input: &PetInput) {
        for command in &input.commands {
            if self.turn.background && !matches!(command, PetCommand::ExcludeApp(_)) {
                continue;
            }
            let steps = match command {
                PetCommand::HideFor(_) => continue,
                PetCommand::ExcludeApp(app) => {
                    self.exclude(app);
                    continue;
                }
                PetCommand::Sit => vec![Step::still(
                    ActionKind::Sit,
                    InterruptPriority::Summon,
                    15_000,
                )],
                PetCommand::Sleep => vec![Step::still(
                    ActionKind::Sleep,
                    InterruptPriority::Summon,
                    120_000,
                )],
                PetCommand::ComeHere => {
                    let to = self.beside_cursor();
                    let mut come =
                        self.hurry(ActionKind::Run, InterruptPriority::Summon, to, 300, 2_000);
                    come.duration_ms = come.duration_ms.max(400);
                    vec![come]
                }
            };
            if self.hold.is_some() || self.current_priority() > InterruptPriority::Summon {
                continue;
            }
            let mut plan = Vec::new();
            if self.rng.chance((1.0 - self.stats.comfort) * 0.5) {
                plan.push(Step::still(
                    ActionKind::LookAt,
                    InterruptPriority::Summon,
                    1_200,
                ));
            }
            plan.extend(steps);
            self.force(plan);
        }
    }

    fn exclude(&mut self, app: &str) {
        let known = self
            .config
            .excluded_apps
            .iter()
            .any(|excluded| excluded.eq_ignore_ascii_case(app));
        if !known {
            self.config.excluded_apps.push(app.to_string());
        }
        self.surfaces = Arc::default();
        let sitting_there = self
            .perch
            .as_ref()
            .is_some_and(|p| p.owner.eq_ignore_ascii_case(app));
        if sitting_there {
            self.drop_from_window(Vec::new(), ActionKind::Land);
        }
    }

    fn beside_cursor(&self) -> Point {
        let side = if self.position.x >= self.cursor.x {
            80.0
        } else {
            -80.0
        };
        self.clamp(Point::new(
            self.cursor.x + side,
            self.cursor.y + self.config.size_px / 2.0,
        ))
    }

    fn summon(&mut self) {
        if self.hidden || self.hold.is_some() {
            return;
        }
        if self.current_priority() > InterruptPriority::Summon {
            return;
        }
        self.cue_sound(SoundCue::Summon);
        let to = self.beside_cursor();
        self.detach();
        if self.position.distance_to(to) > 1_200.0 {
            let area = self.area_at(to);
            let edge = if to.x < area.center().x {
                area.left()
            } else {
                area.right()
            };
            self.position = self.clamp(Point::new(edge, to.y));
        }
        let mut come = self.hurry(ActionKind::Run, InterruptPriority::Summon, to, 300, 2_000);
        come.duration_ms = come.duration_ms.max(400);
        let rest = Step::still(ActionKind::Sit, InterruptPriority::Autonomous, 8_000);
        self.force(vec![come, rest]);
    }

    fn drop_from_window(&mut self, mut lead: Vec<Step>, landing: ActionKind) {
        self.detach();
        self.surfaces = Arc::default();
        self.requests.push(ShellRequest::QueryWindowList);
        let priority = InterruptPriority::FallStartle;
        if self.hold.is_some() || self.current_priority() > priority {
            return;
        }
        let (to, _) = self.surface_below(self.position);
        lead.push(self.fall_step(self.position, to, priority));
        let settle = if landing == ActionKind::Splat {
            1_200
        } else {
            250
        };
        lead.push(Step::still(landing, priority, settle));
        lead.push(Self::stand(4_000));
        self.force(lead);
    }

    fn apply_windows(&mut self, input: &PetInput, cache: &mut Option<WindowCache>) {
        if let Some(windows) = &input.windows {
            let scene = cache.get_or_insert_with(|| {
                let size = self.config.size_px;
                let perch = PerchConfig::new(size, size * 0.8, size * 0.5, self.config.convention);
                let mut surfaces = build_perch_surfaces(
                    windows,
                    self.allowed_displays(),
                    &self.config.excluded_apps,
                    &perch,
                );
                if !input.desktop_icons.is_empty() {
                    surfaces.extend(build_desktop_icon_surfaces(
                        &input.desktop_icons,
                        windows,
                        self.allowed_displays(),
                        &perch,
                    ));
                }
                WindowCache {
                    windows: Arc::from(windows.as_slice()),
                    surfaces: surfaces.into(),
                }
            });
            self.windows = scene.windows.clone();
            self.surfaces = scene.surfaces.clone();
            if self.perch_wanted && self.hold.is_none() && !self.turn.window_busy {
                self.jump_to_surface(windows);
            }
        }
        for event in &input.window_events {
            self.apply_window_event(*event);
        }
        for &(id, event) in &input.targeted_window_events {
            if self.perch.as_ref().is_some_and(|p| p.window_id == id) {
                self.apply_window_event(event);
            }
        }
    }

    fn jump_to_surface(&mut self, windows: &[WindowSnapshot]) {
        let current = self.perch.as_ref().map(|p| p.window_id);
        let choices: Vec<PerchSurface> = self
            .surfaces
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    SurfaceKind::WindowTop | SurfaceKind::TaskbarOrDock | SurfaceKind::DesktopIcon
                ) && (s.window_id != current || current.is_none())
                    && (s.anchor_coord - self.position.y).abs() > self.config.size_px * 0.20
            })
            .cloned()
            .collect();
        let Some(best) = score_surfaces(&choices, self.position, self.cursor, None)
            .into_iter()
            .next()
        else {
            return;
        };
        let window = windows
            .iter()
            .find(|w| Some(w.id) == best.surface.window_id);
        let edge = &best.surface;
        let inset = (self.config.size_px * 0.32).min((edge.span_end - edge.span_start) * 0.48);
        let mut point = edge.nearest_point(self.position);
        point.x = point
            .x
            .clamp(edge.span_start + inset, edge.span_end - inset);
        let to = if let Some(window) = window {
            let Some((seat, _)) = self.fit_perch(window.bounds, point.x, window.is_box) else {
                return;
            };
            seat
        } else {
            self.clamp(point)
        };
        if self.position.distance_to(to) < self.config.size_px * 0.2 || !self.room_at(to) {
            return;
        }
        let perch = window.map(Perch::from_window);
        let side = if to.x < self.position.x { -1.0 } else { 1.0 };
        let focus = Point::new(to.x + side * self.config.size_px * 0.28, to.y + 15.0);
        let is_icon = edge.kind == SurfaceKind::DesktopIcon;
        self.visit(to, focus, perch, false);
        if is_icon && !self.config.reduced_motion {
            self.queue.push_back(Step::still(
                ActionKind::PawTap,
                InterruptPriority::Autonomous,
                550,
            ));
            self.queue.push_back(Step::still(
                ActionKind::Sit,
                InterruptPriority::Autonomous,
                2_500,
            ));
        }
    }

    fn fit_perch(&self, bounds: Rect, x: f32, is_box: bool) -> Option<(Point, bool)> {
        let size = self.config.size_px;
        let config = PerchConfig::new(size, size * 0.8, size * 0.5, self.config.convention);
        let (min_w, min_h, min_span, margin) = if is_box {
            (
                MIN_BOX_WIDTH,
                MIN_BOX_HEIGHT,
                (config.min_span_px * 0.65)
                    .max(36.0)
                    .min(config.min_span_px),
                size * 0.14,
            )
        } else {
            (
                MIN_PERCH_WIDTH,
                MIN_PERCH_HEIGHT,
                config.min_span_px,
                size * 0.25,
            )
        };
        if bounds.width < min_w || bounds.height < min_h {
            return None;
        }
        self.allowed_displays()
            .iter()
            .filter_map(|display| {
                let area = display.work_area;
                let headroom = bounds.top() - area.top();
                let left = bounds.left().max(area.left());
                let right = bounds.right().min(area.right());
                if right - left < min_span
                    || headroom < config.pet_loaf_height
                    || bounds.top() >= area.bottom()
                {
                    return None;
                }
                let inset = margin.min((right - left) * 0.45);
                let low = (left + inset).max(area.left() + size * 0.5);
                let high = (right - inset).min(area.right() - size * 0.5);
                if low > high {
                    return None;
                }
                Some((
                    Point::new(x.clamp(low, high), bounds.top()),
                    headroom < config.pet_standing_height,
                ))
            })
            .min_by(|(a, _), (b, _)| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
    }

    fn rest_on_edge(&mut self, loaf: bool) {
        let action = if loaf {
            ActionKind::Loaf
        } else {
            ActionKind::Sit
        };
        self.force(vec![Step::still(
            action,
            InterruptPriority::Autonomous,
            10_000,
        )]);
    }

    fn apply_window_event(&mut self, event: TrackedWindowEvent) {
        let Some(mut perch) = self.perch.clone() else {
            return;
        };
        let startle = Step::still(ActionKind::Startle, InterruptPriority::FallStartle, 600);
        match event {
            TrackedWindowEvent::Moved { dx, dy, speed_px_s } => {
                if speed_px_s > SHAKE_SPEED && dx != 0.0 {
                    self.shakes.push_back((self.now_ms, dx.signum()));
                }
                while self
                    .shakes
                    .front()
                    .is_some_and(|&(then, _)| self.now_ms - then > SHAKE_WINDOW_MS)
                {
                    self.shakes.pop_front();
                }
                let reversals = self
                    .shakes
                    .iter()
                    .zip(self.shakes.iter().skip(1))
                    .filter(|(a, b)| a.1 != b.1)
                    .count();
                if reversals >= 2 {
                    self.drop_from_window(Vec::new(), ActionKind::Splat);
                    return;
                }
                self.balance(dx, dy);
                if let Some(point) = &mut self.scene.focus {
                    point.x += dx;
                    point.y += dy;
                }
                perch.bounds.x += dx;
                perch.bounds.y += dy;
                if self.scene.contact.is_some() {
                    self.perch = Some(perch);
                    self.move_contact(dx, dy);
                    return;
                }
                let target = self.motion.map_or(self.position, |motion| motion.to);
                let Some((seat, loaf)) = self.fit_perch(perch.bounds, target.x + dx, perch.is_box)
                else {
                    self.position = self.clamp(self.position);
                    self.drop_from_window(Vec::new(), ActionKind::Land);
                    return;
                };
                self.perch = Some(perch);
                if let Some(motion) = self.motion.as_mut() {
                    motion.to = seat;
                } else {
                    self.position = seat;
                    if loaf && self.action != ActionKind::Loaf {
                        self.rest_on_edge(true);
                    }
                }
            }
            TrackedWindowEvent::Resized(bounds) => {
                if perch.is_box || self.scene.interior || self.scene.contact.is_some() {
                    self.drop_from_window(Vec::new(), ActionKind::Land);
                    return;
                }
                let Some((seat, loaf)) = self.fit_perch(bounds, self.position.x, false) else {
                    self.position = self.clamp(self.position);
                    self.drop_from_window(Vec::new(), ActionKind::Land);
                    return;
                };
                perch.bounds = bounds;
                self.position = seat;
                self.perch = Some(perch);
                if self.motion.is_some() || (loaf && self.action != ActionKind::Loaf) {
                    self.rest_on_edge(loaf);
                }
            }
            TrackedWindowEvent::Minimized | TrackedWindowEvent::Closed => {
                self.drop_from_window(vec![startle], ActionKind::Land);
            }
            TrackedWindowEvent::Maximized => {
                self.drop_from_window(Vec::new(), ActionKind::Land);
            }
            TrackedWindowEvent::Occluded => {
                let look = Step::still(ActionKind::LookAt, InterruptPriority::FallStartle, 1_500);
                self.drop_from_window(vec![look], ActionKind::Land);
            }
        }
    }

    fn mood(&self) -> LureMood {
        let sleepy = circadian_bias(self.local_hour).sleepy;
        LureMood {
            sleepiness: if self.asleep() {
                1.0
            } else {
                0.8 * sleepy + 0.3 * (1.0 - self.stats.energy)
            },
            boredom: (self.stats.curiosity + self.stats.playfulness) / 2.0,
        }
    }

    fn apply_lure(&mut self, input: &PetInput, dt_ms: u64) {
        if self.hold.is_some() {
            return;
        }
        let under_cursor = Rect::new(input.cursor.x, input.cursor.y, 1.0, 1.0);
        let diagonal = display_for_rect(&self.displays, &under_cursor)
            .map_or(0.0, |d| d.frame.width.hypot(d.frame.height));
        let sample = LureSample {
            now_ms: self.now_ms,
            cursor: input.cursor,
            pet: self.center(),
            display_diagonal: diagonal,
            primary_down: input.primary_down,
            working: self.guard.is_working(self.now_ms),
            ms_since_click_or_key: self.guard.ms_since_input(self.now_ms),
        };
        let mood = self.mood();
        let event = self.lure.observe(&sample, mood);
        let distance = self.center().distance_to(input.cursor);
        if self.now_ms < self.avoid_until_ms {
            self.lure.reset();
            let evading = self.action == ActionKind::Run && self.motion.is_some();
            if distance < AVOID_PX * self.scale().max(1.0) && !evading {
                let to = self.evade_target(input.cursor);
                let evade = self.hurry(ActionKind::Run, InterruptPriority::Lure, to, 300, 2_000);
                if self.run(vec![evade]) {
                    self.detach();
                }
            }
            return;
        }
        let asleep = self.asleep();
        if asleep && !event.wiggle {
            return;
        }
        if self.current_priority() > InterruptPriority::Lure {
            return;
        }
        let look = Step::still(ActionKind::LookAt, InterruptPriority::Lure, 1_500);
        if asleep {
            self.force(vec![look]);
            self.face_cursor();
            return;
        }
        match self.lure.band() {
            InterestBand::Stalk | InterestBand::Follow => {
                if distance > ABANDON_PX || (self.following && self.cursor_speed() > ABANDON_SPEED)
                {
                    self.abandon();
                    return;
                }
                let speed = self.cursor_speed();
                if !self.following && speed > ABANDON_SPEED {
                    return;
                }
                // The pointer can keep moving within reach indefinitely. Let
                // the last step settle instead of freezing a paw in midair.
                let settled = (FOLLOW_NEAR_PX..=FOLLOW_FAR_PX).contains(&distance)
                    && self.follow_velocity.x.hypot(self.follow_velocity.y) < 8.0 * self.scale();
                let action = if settled {
                    ActionKind::Stand
                } else if self.lure.band() == InterestBand::Stalk {
                    ActionKind::Stalk
                } else if distance > 300.0
                    || (self.following && self.action == ActionKind::Run && distance > 265.0)
                {
                    ActionKind::Run
                } else {
                    ActionKind::Walk
                };
                let started = !self.following;
                if started || self.action != action {
                    self.force(vec![Step::still(action, InterruptPriority::Lure, 500)]);
                    self.following = true;
                    self.detach();
                }
                self.ends_ms = self.now_ms + 500;
                self.face_cursor();
                if started {
                    self.follow_velocity = Point::default();
                    self.follow(input, dt_ms.min(FRAME_MS));
                }
            }
            InterestBand::Look => {
                if self.action == ActionKind::LookAt && self.priority == InterruptPriority::Lure {
                    self.ends_ms = self.now_ms + 1_500;
                } else {
                    self.force(vec![look]);
                }
                self.face_cursor();
            }
            InterestBand::Ignore | InterestBand::Glance => {
                if self.following {
                    self.following = false;
                    self.ends_ms = self.now_ms;
                }
            }
        }
    }

    fn abandon(&mut self) {
        self.lure.reset();
        self.face_cursor();
        self.force(vec![Step::still(
            ActionKind::Sit,
            InterruptPriority::Autonomous,
            8_000,
        )]);
    }

    fn follow(&mut self, input: &PetInput, dt_ms: u64) {
        let center = self.center();
        let distance = center.distance_to(input.cursor);
        if distance > ABANDON_PX {
            self.abandon();
            return;
        }
        let still = self.now_ms - self.cursor_moved_ms >= CATCH_STILL_MS;
        if distance <= FOLLOW_FAR_PX && still {
            let cooldown = self.rng.range_ms(20_000, 60_000);
            self.force(vec![Step::still(
                ActionKind::PawTap,
                InterruptPriority::Lure,
                800,
            )]);
            self.lure.on_caught(self.now_ms, cooldown);
            self.stats.comfort = (self.stats.comfort + 0.05).min(1.0);
            return;
        }
        let speed = match self.action {
            ActionKind::Run => RUN_SPEED,
            ActionKind::Stalk => STALK_SPEED,
            _ => CHASE_SPEED,
        } * self.scale();
        let gap = distance - FOLLOW_OFFSET_PX;
        let velocity = if (FOLLOW_NEAR_PX..=FOLLOW_FAR_PX).contains(&distance) || distance < 1.0 {
            Point::default()
        } else {
            let rate = (gap * 7.5).clamp(-speed, speed) / distance;
            Point::new(
                (input.cursor.x - center.x) * rate,
                (input.cursor.y - center.y) * rate,
            )
        };
        let dt = dt_ms.min(50) as f32;
        let response = 1.0 - (-dt / 42.0).exp2();
        let ease = |from: f32, to: f32| {
            let next = from + (to - from) * response;
            if next.abs() < 0.25 {
                0.0
            } else {
                next
            }
        };
        let current = &mut self.follow_velocity;
        current.x = ease(current.x, velocity.x);
        current.y = ease(current.y, velocity.y);
        let offset = Point::new(current.x * dt / 1000.0, current.y * dt / 1000.0);
        let next = self.clamp(Point::new(
            self.position.x + offset.x,
            self.position.y + offset.y,
        ));
        let blocked = self.guard.is_typing(self.now_ms)
            && input
                .active_window
                .is_some_and(|window| inside_window_interior(next, &window));
        if blocked {
            self.follow_velocity = Point::default();
        } else {
            self.move_to(next);
        }
    }

    fn apply_typing(&mut self, input: &PetInput) {
        let Some(window) = input.active_window else {
            return;
        };
        if !self.guard.is_typing(self.now_ms) || self.hold.is_some() {
            return;
        }
        if self
            .motion
            .is_some_and(|motion| !inside_window_interior(motion.to, &window))
        {
            return;
        }
        let area = self.area_at(self.position);
        let Some(to) = typing_vacate_target(self.position, &window, &area, self.config.size_px)
        else {
            if self.motion.is_some_and(|motion| motion.crosses(&window)) {
                self.motion = None;
                self.queue.clear();
                self.ends_ms = self.now_ms;
            }
            return;
        };
        let leave = self.hurry(ActionKind::Run, InterruptPriority::Summon, to, 200, 1_500);
        if self.run(vec![leave, Self::stand(3_000)]) {
            self.detach();
        }
    }

    fn apply_petting(
        &mut self,
        input: &PetInput,
        guard: GuardDecision,
        overlay: &mut OverlayMicroMotion,
    ) {
        if self.click_through
            || guard.working
            || input.primary_down
            || input.input_lost
            || !input.events.is_empty()
            || self.config.reduced_motion
            || overlay.active
            || self.inspection_phase().is_some()
            || !matches!(
                self.action,
                ActionKind::Sit | ActionKind::Stand | ActionKind::Loaf | ActionKind::LookAt
            )
        {
            self.guard.petting = Default::default();
            return;
        }
        let x = guard.input_window_enabled.then_some(input.cursor.x);
        let Some((t, started)) = self
            .guard
            .petting
            .sample(self.now_ms, x, self.config.size_px)
        else {
            return;
        };
        if started {
            self.stats.comfort = (self.stats.comfort + 0.025).min(1.);
            self.cue_sound(SoundCue::Stroke(self.config.species));
        }
        let angle = t * std::f32::consts::PI;
        let weight = angle.sin().powi(2);
        overlay.active = true;
        overlay.blink_amount = (1.5 * weight).min(1.);
        overlay.secondary.blush = (0.35 + 0.65 * weight).min(1.0);
        overlay.secondary.emote = crate::Emote::Heart(t);
        match self.config.species {
            crate::PetSpecies::Cat => {
                overlay.head_yaw = -0.85 * weight;
                overlay.tail_flick = weight * (2. * angle).sin();
            }
            crate::PetSpecies::Dog => {
                overlay.tail_flick = weight * (6. * angle).sin();
                overlay.head_yaw = 0.4 * weight;
            }
            crate::PetSpecies::Rabbit => {
                overlay.ear_twitch = weight * (0.85 + 0.5 * (5. * angle).sin());
            }
            crate::PetSpecies::Fox => {
                overlay.ear_twitch = weight * (0.8 + 0.35 * (4. * angle).sin());
                overlay.tail_flick = weight * (4. * angle).sin();
                overlay.head_yaw = -0.45 * weight;
            }
            crate::PetSpecies::Bear => {
                overlay.head_yaw = 0.65 * weight * (2. * angle).sin();
                overlay.ear_twitch = weight * 0.55;
            }
            crate::PetSpecies::Hamster => {
                overlay.ear_twitch = weight * (0.8 + 0.35 * (6. * angle).sin());
                overlay.head_yaw = -0.35 * weight;
            }
        }
    }

    fn apply_micro(&mut self) -> OverlayMicroMotion {
        if let Some(kind) = self
            .scene
            .contact
            .filter(|_| self.action != ActionKind::Jump)
        {
            self.variation = if kind == SurfaceKind::WindowBottom {
                MotionVariant::Traverse
            } else {
                self.facing = if kind == SurfaceKind::WindowLeft {
                    Facing::Right
                } else {
                    Facing::Left
                };
                MotionVariant::Push
            };
            return OverlayMicroMotion {
                active: true,
                ..Default::default()
            };
        }
        if !self.action.is_rest() || self.motion.is_some() || self.hold.is_some() {
            self.stop_micro();
            return OverlayMicroMotion::default();
        }
        if self.inspection_phase().is_some() {
            self.variation = if self
                .scene
                .focus
                .is_some_and(|point| point.y < self.center().y)
            {
                MotionVariant::GlanceUp
            } else if self.scene.reach {
                MotionVariant::ReachOver
            } else {
                MotionVariant::Inspect
            };
            return OverlayMicroMotion {
                active: self.inspection_resume().is_none(),
                ..Default::default()
            };
        }
        let power = if self.config.is_power_saving() {
            2.0
        } else {
            1.0
        };
        let window = MicroWindow {
            now_ms: self.now_ms,
            rest_until_ms: self.ends_ms.saturating_sub(200),
            sleeping: self.asleep(),
            interval_scale: self.config.effective_liveliness().rest_interval_scale() * power,
        };
        let ratio = self.config.autonomous_budget_ratio();
        let budget = &mut self.micro_budget;
        let now = self.now_ms;
        let was_active = self.micro.is_active();
        let (mut overlay, finished) = self.micro.tick(window, &mut self.rng, |duration| {
            budget.allows(now, duration + BUDGET_MARGIN_MS, ratio)
        });
        if let Some((start, end)) = finished {
            self.micro_budget.record(start, end);
        }
        if !overlay.active {
            self.variation = MotionVariant::Regular;
        } else if !was_active
            && !self.config.reduced_motion
            && matches!(self.action, ActionKind::Stand | ActionKind::Sit)
            && self.micro.can_gesture()
        {
            self.variation = self.repertoire.gesture(self.config.species, self.action);
        }
        if self.variation != MotionVariant::Regular {
            overlay = OverlayMicroMotion {
                active: true,
                ..Default::default()
            };
        }
        overlay
    }

    fn next_wake(&self, blending: bool, overlay: &OverlayMicroMotion) -> Option<u64> {
        if self.hidden {
            return self.fullscreen.timed_hide_until();
        }
        if let Some(until) = self.settle_until_ms {
            return Some(if blending {
                (self.now_ms + FRAME_MS).min(until)
            } else {
                until
            });
        }
        let turning = self.action == ActionKind::LookAt && self.now_ms < self.started_ms + 400;
        let animating = blending
            || overlay.active
            || turning
            || self.hold.is_some()
            || self.following
            || self.motion.is_some()
            || !self.action.is_rest();
        let frame = animating.then_some(self.now_ms + FRAME_MS);
        let micro = self
            .micro
            .next_wake_ms()
            .filter(|&at| self.micro.is_active() || at + 1_400 < self.ends_ms);
        [
            frame,
            micro,
            Some(self.ends_ms),
            self.guard.next_deadline_ms(self.now_ms),
            self.scene.deadline(),
            self.inspection_resume(),
        ]
        .into_iter()
        .flatten()
        .filter(|&at| at > self.now_ms)
        .min()
        .or(Some(self.now_ms + FRAME_MS))
    }

    fn track_pose(&mut self, overlay: &mut OverlayMicroMotion) -> bool {
        if self.hidden
            || self.settle_until_ms.is_some()
            || self.config.reduced_motion
            || self.scene.contact.is_some() && self.action != ActionKind::Jump
        {
            self.tracking = Default::default();
            return false;
        }
        let center = self.center();
        let interest = self
            .scene
            .focus
            .filter(|_| self.action != ActionKind::Sit || self.inspection_phase().is_some());
        let interest = interest.or(self
            .turn
            .partner
            .filter(|_| self.action == ActionKind::LookAt));
        let focus = interest.unwrap_or(self.cursor);
        let dx = focus.x - center.x;
        let dy = focus.y - center.y;
        let distance = dx.hypot(dy);
        let watching = self.lure.band() >= InterestBand::Glance
            || (self.priority == InterruptPriority::Lure
                && matches!(self.action, ActionKind::LookAt | ActionKind::PawTap))
            || (self.priority == InterruptPriority::Summon && self.action == ActionKind::Run);
        let attention = if self.hold.is_some() || self.asleep() || self.click_through {
            0.0
        } else if watching || interest.is_some() {
            1.0
        } else if self.action.is_rest() && !self.guard.is_working(self.now_ms) {
            // A nearby pointer draws a glance without adding chase interest.
            ((1.15 - distance / self.config.size_px.max(1.0)) * 1.8).clamp(0.0, 0.72)
        } else {
            0.0
        };
        let target = if attention > 0.0 {
            let scale = attention / distance.max(self.config.size_px * 0.36).max(1.0);
            Point::new(dx * scale, dy * scale)
        } else {
            Point::default()
        };
        let (tracking, moving) = self.tracking.sample(self.now_ms, self.facing, target);
        overlay.tracking = tracking;
        moving
    }

    fn output(
        &mut self,
        input: &PetInput,
        guard: GuardDecision,
        mut overlay: OverlayMicroMotion,
    ) -> StepOutput {
        let phase = self.phase();
        overlay.variation = self.variation;
        let blend = self.blend_from.and_then(|(from, at)| {
            let elapsed = self.now_ms.saturating_sub(at);
            if elapsed >= u64::from(BLEND_MS) {
                return None;
            }
            overlay.from_variation = from.variation;
            Some(BlendState {
                from_action: from.action,
                from_phase: from.phase,
                to_action: self.action,
                elapsed_ms: elapsed as u32,
                duration_ms: BLEND_MS,
            })
        });
        overlay.support_lag = self.balance(0.0, 0.0);
        let secondary_moving =
            if self.hidden || self.settle_until_ms.is_some() || self.config.reduced_motion {
                self.secondary.reset();
                false
            } else {
                let mut blush = overlay.secondary.blush;
                let mut emote = overlay.secondary.emote;
                if self.action == ActionKind::HoldBottom {
                    blush = blush.max(0.65);
                    if let Some(hold) = &self.hold {
                        let ms = hold.physics.held_ms();
                        if ms >= 400 && !hold.asleep {
                            emote = crate::Emote::Heart(((ms - 400) % 1_600) as f32 / 1_600.0);
                        }
                    }
                } else if self.asleep() && overlay.active && matches!(emote, crate::Emote::None) {
                    emote = crate::Emote::SleepZ(phase);
                }
                let (secondary, sec_moving) = self.secondary.sample(self.now_ms, blush, emote);
                overlay.secondary = secondary;
                sec_moving
            };
        let moving = self.track_pose(&mut overlay)
            || overlay.support_lag != Point::default()
            || secondary_moving;
        let next_wake_ms = self.next_wake(blend.is_some() || moving, &overlay);
        self.shown = KeyPose {
            action: self.action,
            phase,
            variation: self.variation,
        };
        self.shown_facing = overlay.tracking.turn.map_or(self.facing, |t| {
            if t.body < 0.0 {
                Facing::Left
            } else {
                Facing::Right
            }
        });
        let distance = self.center().distance_to(input.cursor);
        let idle = input
            .cursor_idle_ms
            .unwrap_or_else(|| self.now_ms - self.cursor_moved_ms);
        let mut poll = recommended_cursor_poll_hz(self.hidden, self.action, distance, idle);
        if self.following {
            poll = poll.max(60);
        }
        let body = self.bounds();
        let mode = if self.perch.is_some() || self.config.activity_range != ActivityRange::Free {
            MovementMode::Perch
        } else {
            MovementMode::Floor
        };
        StepOutput {
            position: self.position,
            display_id: display_for_rect(&self.displays, &body)
                .map_or_else(String::new, |d| d.display_id.clone()),
            facing: self.shown_facing,
            mode,
            action: self.action,
            priority: self.priority,
            phase,
            stride_phase: self.stride_phase,
            asleep: self.asleep(),
            visible: !self.hidden,
            blend,
            overlay,
            hold: self.hold.as_ref().map(|h| h.physics.pose()),
            milestone: self
                .hold
                .as_ref()
                .map(|h| hold_milestone(h.physics.zone(), h.physics.held_ms())),
            input_window_enabled: guard.input_window_enabled,
            cursor_shape: guard.cursor_shape,
            interest: self.lure.interest,
            cursor_poll_hz: poll,
            decision: self.decision,
            sound_cue: if !self.hidden && self.config.sound_enabled {
                self.pending_sound.take()
            } else {
                self.pending_sound = None;
                None
            },
            requests: std::mem::take(&mut self.requests),
            next_wake_ms,
        }
    }

    pub(super) fn cue_sound(&mut self, cue: SoundCue) {
        if self.config.sound_enabled && !self.hidden && !self.fullscreen.is_hidden() {
            self.pending_sound = Some(cue);
        }
    }
}
