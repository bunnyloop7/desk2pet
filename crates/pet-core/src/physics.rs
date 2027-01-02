use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::action::{ActionKind, Facing};
use crate::config::BodyProfile;
use crate::geometry::{clamp_to_work_areas, DisplayInfo, Footprint, Point};

pub const HOLD_STEP_S: f32 = 1.0 / 120.0;
pub const MAX_HOLD_FRAME_S: f32 = 0.05;
pub const MAX_THROW_PX: f32 = 400.0;
pub const THROW_SPEED_PX_S: f32 = 600.0;
const MIN_TARGET_PX: f32 = 24.0;
const VELOCITY_WINDOW_MS: u64 = 100;
const MIN_VELOCITY_SPAN_MS: u64 = 8;
const MAX_CURSOR_SPEED: f32 = 5000.0;
const MAX_SWING: f32 = 1.0;
const MAX_LAG: f32 = 1.0;
const THROW_SECONDS: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrabZone {
    Scruff,
    Armpits,
    Belly,
    Bottom,
    Tail,
}

impl GrabZone {
    pub fn hold_action(self) -> ActionKind {
        match self {
            Self::Scruff => ActionKind::HoldScruff,
            Self::Armpits => ActionKind::HoldArmpits,
            Self::Belly => ActionKind::HoldBelly,
            Self::Bottom | Self::Tail => ActionKind::HoldBottom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldMilestone {
    Calm,
    Squirm,
    Escape,
    Kick,
    Wiggle,
    Purr,
    Asleep,
}

pub fn hold_milestone(zone: GrabZone, held_ms: u64) -> HoldMilestone {
    match zone {
        GrabZone::Scruff if held_ms >= 6_000 => HoldMilestone::Escape,
        GrabZone::Scruff if held_ms >= 3_000 => HoldMilestone::Squirm,
        GrabZone::Armpits if held_ms >= 8_000 => HoldMilestone::Kick,
        GrabZone::Belly if held_ms >= 8_000 => HoldMilestone::Wiggle,
        GrabZone::Bottom if held_ms >= 20_000 => HoldMilestone::Asleep,
        GrabZone::Bottom => HoldMilestone::Purr,
        _ => HoldMilestone::Calm,
    }
}

pub fn hit_test_grab_zone(
    local_point: Point,
    pet_size_px: f32,
    facing: Facing,
    profile: &BodyProfile,
) -> GrabZone {
    let extent = pet_size_px.max(MIN_TARGET_PX * 4.0);
    let margin = (extent - pet_size_px) / 2.0;
    let forward = match facing {
        Facing::Right => local_point.x,
        Facing::Left => pet_size_px - local_point.x,
    } + margin;
    let down = local_point.y + margin;
    if !(0.0..extent).contains(&forward) || !(0.0..extent).contains(&down) {
        return GrabZone::Bottom;
    }
    // Four columns would leave only 8 px of the head inside a 64 px
    // window. Stack the grips vertically without extending the input window.
    let column = extent / 4.0;
    let shoulder = extent - margin - column;
    let belly = shoulder - column;
    let tail = (margin + pet_size_px * 0.25).min(belly);
    let belly_top = extent * if margin > 0.0 { 0.5 } else { 0.375 };
    let zone = if forward >= shoulder {
        if down < extent / 2.0 {
            GrabZone::Scruff
        } else {
            GrabZone::Armpits
        }
    } else if forward < tail && (margin == 0.0 || down < extent / 2.0) {
        GrabZone::Tail
    } else if forward >= belly && down >= belly_top {
        GrabZone::Belly
    } else {
        GrabZone::Bottom
    };
    if zone != GrabZone::Tail && profile.ungrabbable.contains(&zone) {
        GrabZone::Armpits
    } else {
        zone
    }
}

pub fn stride_phase_for_distance(distance_px: f32, stride_px: f32) -> f32 {
    if stride_px <= 0.0 {
        return 0.0;
    }
    (distance_px / stride_px).rem_euclid(1.0)
}

pub fn foot_slide_error_px(samples: &[(f32, f32)], stride_px: f32) -> f32 {
    let mut worst = 0.0f32;
    let mut planted: Option<(f32, f32, f32)> = None;
    for &(distance, phase) in samples {
        let anchor = distance - phase * stride_px;
        planted = Some(match planted {
            Some((low, high, previous)) if phase >= previous => {
                (low.min(anchor), high.max(anchor), phase)
            }
            _ => (anchor, anchor, phase),
        });
        if let Some((low, high, _)) = planted {
            worst = worst.max(high - low);
        }
    }
    worst
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HoldPose {
    pub position: Point,
    pub swing_angle: f32,
    pub stretch: f32,
    pub width_ratio: f32,
    pub limb_lag: f32,
    #[serde(default)]
    pub head_tilt: f32,
    #[serde(default)]
    pub lower_swing: f32,
    #[serde(default)]
    pub vertical_bob: f32,
    #[serde(default)]
    pub hand_tilt: f32,
    #[serde(default)]
    pub lift_progress: f32,
    #[serde(default)]
    pub approach_ledge: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Release {
    pub from: Point,
    pub landing: Point,
    pub velocity: Point,
    pub thrown: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    value: f32,
    speed: f32,
}

impl Spring {
    fn advance(&mut self, target: f32, stiffness: f32, damping: f32, low: f32, high: f32) {
        self.speed += (stiffness * (target - self.value) - damping * self.speed) * HOLD_STEP_S;
        self.value += self.speed * HOLD_STEP_S;
        if !(low..=high).contains(&self.value) {
            self.value = self.value.clamp(low, high);
            self.speed = 0.0;
        }
    }
}

#[derive(Clone, Debug)]
pub struct HoldPhysics {
    zone: GrabZone,
    max_stretch: f32,
    sag: f32,
    offset: Point,
    cursor: Point,
    last_ms: u64,
    start_ms: u64,
    carried_ms: u64,
    accumulator: f32,
    last_velocity: Point,
    swing: Spring,
    lower_swing: Spring,
    head_tilt: Spring,
    stretch: Spring,
    lag: Spring,
    bob: Spring,
    hand_tilt: Spring,
    lift: Spring,
    approach: Spring,
    approach_target: f32,
    samples: VecDeque<(u64, Point)>,
}

impl HoldPhysics {
    pub fn new(
        zone: GrabZone,
        profile: &BodyProfile,
        now_ms: u64,
        cursor: Point,
        pet_position: Point,
    ) -> Self {
        Self {
            zone,
            max_stretch: profile.max_stretch,
            sag: profile.sag,
            offset: Point::new(pet_position.x - cursor.x, pet_position.y - cursor.y),
            cursor,
            last_ms: now_ms,
            start_ms: now_ms,
            carried_ms: 0,
            accumulator: 0.0,
            last_velocity: Point::default(),
            swing: Spring::default(),
            lower_swing: Spring::default(),
            head_tilt: Spring::default(),
            stretch: Spring {
                value: 1.0,
                speed: 0.0,
            },
            lag: Spring::default(),
            bob: Spring::default(),
            hand_tilt: Spring::default(),
            lift: Spring::default(),
            approach: Spring::default(),
            approach_target: 0.0,
            samples: VecDeque::from([(now_ms, cursor)]),
        }
    }

    pub fn zone(&self) -> GrabZone {
        self.zone
    }

    pub fn held_ms(&self) -> u64 {
        self.last_ms.saturating_sub(self.start_ms) + self.carried_ms
    }

    pub(crate) fn backdate(&mut self, held_ms: u64) {
        self.carried_ms = held_ms;
        if held_ms > 0 {
            self.lift.value = (held_ms as f32 / 220.0).min(1.0);
        }
    }

    pub fn set_approach_ledge(&mut self, closeness: f32) {
        self.approach_target = if closeness.is_finite() {
            closeness.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    pub fn release_velocity(&self) -> Point {
        let (Some(&(first_ms, first)), Some(&(last_ms, last))) =
            (self.samples.front(), self.samples.back())
        else {
            return Point::default();
        };
        let span = last_ms.saturating_sub(first_ms);
        if span < MIN_VELOCITY_SPAN_MS {
            return Point::default();
        }
        let seconds = span as f32 / 1000.0;
        let velocity = Point::new((last.x - first.x) / seconds, (last.y - first.y) / seconds);
        let speed = velocity.x.hypot(velocity.y);
        let scale = if speed > MAX_CURSOR_SPEED {
            MAX_CURSOR_SPEED / speed
        } else {
            1.0
        };
        Point::new(velocity.x * scale, velocity.y * scale)
    }

    pub fn update(&mut self, now_ms: u64, cursor: Point) -> HoldPose {
        let elapsed = now_ms.saturating_sub(self.last_ms) as f32 / 1000.0;
        self.last_ms = self.last_ms.max(now_ms);
        if cursor.x.is_finite() && cursor.y.is_finite() {
            self.cursor = cursor;
        }
        self.samples.push_back((self.last_ms, self.cursor));
        while self
            .samples
            .front()
            .is_some_and(|&(then, _)| self.last_ms.saturating_sub(then) > VELOCITY_WINDOW_MS)
        {
            self.samples.pop_front();
        }
        let velocity = self.release_velocity();
        let dt_acc = elapsed.clamp(HOLD_STEP_S, MAX_HOLD_FRAME_S);
        let accel_x = ((velocity.x - self.last_velocity.x) / dt_acc).clamp(-4500.0, 4500.0);
        let accel_y = ((velocity.y - self.last_velocity.y) / dt_acc).clamp(-4500.0, 4500.0);
        self.last_velocity = velocity;

        let zone_swing = match self.zone {
            GrabZone::Scruff => 1.05,
            GrabZone::Armpits => 0.96,
            GrabZone::Belly => 0.72,
            GrabZone::Bottom | GrabZone::Tail => 0.56,
        };
        let swing_target = ((-velocity.x * 0.00034 - accel_x * 0.000055) * zone_swing)
            .clamp(-MAX_SWING, MAX_SWING);
        let lift_ramp = ((self.held_ms() as f32) / 220.0).clamp(0.0, 1.0);
        let gravity_pull = self.sag * (0.48 + 0.18 * lift_ramp);
        let pull = (gravity_pull - velocity.y * 0.00028 - accel_y * 0.000045).clamp(0.0, 1.0);
        let stretch_target = 1.0 + (self.max_stretch - 1.0) * pull;
        let lag_target = (-velocity.x * 0.00048 - accel_x * 0.00006).clamp(-MAX_LAG, MAX_LAG);
        let bob_target = ((-velocity.y * 0.00014 - accel_y * 0.00003) * (0.55 + 0.45 * self.sag))
            .clamp(-0.22, 0.22);
        let hand_tilt_target = (velocity.x * 0.00024).clamp(-0.34, 0.34);

        self.accumulator += elapsed.min(MAX_HOLD_FRAME_S);
        while self.accumulator >= HOLD_STEP_S {
            self.accumulator -= HOLD_STEP_S;
            self.swing
                .advance(swing_target, 96.0, 9.0 + 6.0 * (1.0 - self.sag), -1.2, 1.2);
            let lower_target = (self.swing.value * 1.28 + lag_target * 0.22).clamp(-1.35, 1.35);
            self.lower_swing.advance(
                lower_target,
                56.0,
                6.2 + 4.2 * (1.0 - self.sag),
                -1.35,
                1.35,
            );
            let head_target = (-self.swing.value * 0.42).clamp(-0.52, 0.52);
            self.head_tilt
                .advance(head_target, 130.0, 16.0, -0.55, 0.55);
            self.stretch
                .advance(stretch_target, 150.0, 14.5, 1.0, self.max_stretch);
            self.lag.advance(lag_target, 64.0, 9.2, -MAX_LAG, MAX_LAG);
            self.bob.advance(bob_target, 110.0, 12.0, -0.25, 0.25);
            self.hand_tilt
                .advance(hand_tilt_target, 140.0, 18.0, -0.38, 0.38);
            self.lift.advance(1.0, 175.0, 22.0, 0.0, 1.0);
            self.approach
                .advance(self.approach_target, 120.0, 16.0, 0.0, 1.0);
        }
        self.pose()
    }

    pub fn pose(&self) -> HoldPose {
        HoldPose {
            position: Point::new(self.cursor.x + self.offset.x, self.cursor.y + self.offset.y),
            swing_angle: self.swing.value,
            stretch: self.stretch.value,
            width_ratio: 1.0 / self.stretch.value.sqrt(),
            limb_lag: self.lag.value,
            head_tilt: self.head_tilt.value,
            lower_swing: self.lower_swing.value,
            vertical_bob: self.bob.value,
            hand_tilt: self.hand_tilt.value,
            lift_progress: self.lift.value,
            approach_ledge: self.approach.value,
        }
    }

    pub fn release(&self, displays: &[DisplayInfo], footprint: Footprint) -> Release {
        let held = self.pose().position;
        let clamp =
            |point| clamp_to_work_areas(displays, point, footprint).map_or(point, |p| p.position);
        let from = clamp(held);
        let velocity = self.release_velocity();
        let thrown = velocity.x.hypot(velocity.y) > THROW_SPEED_PX_S;
        let (dx, dy) = if thrown {
            (
                (velocity.x * THROW_SECONDS).clamp(-MAX_THROW_PX, MAX_THROW_PX),
                (velocity.y * THROW_SECONDS * 0.5).clamp(-MAX_THROW_PX, MAX_THROW_PX),
            )
        } else {
            (0.0, 0.0)
        };
        let mut landing = clamp(Point::new(from.x + dx, from.y + dy));
        landing.x = landing
            .x
            .clamp(from.x - MAX_THROW_PX, from.x + MAX_THROW_PX);
        Release {
            from,
            landing,
            velocity,
            thrown,
        }
    }
}
