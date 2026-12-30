use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::action::ActionKind;
use crate::geometry::Point;

pub const LURE_RADIUS_PX: f32 = 280.0;
pub const WIGGLE_WINDOW_MS: u64 = 1200;
const HALF_LIFE_MS: f32 = 4000.0;
const WIGGLE_REVERSALS: usize = 3;
const WIGGLE_GAIN: f32 = 0.5;
const APPROACH_GAIN_PER_S: f32 = 0.1;
const APPROACH_MAX_SPEED: f32 = 400.0;
const APPROACH_MIN_PX: f32 = 16.0;
const DWELL_GAIN: f32 = 0.15;
const DWELL_MS: u64 = 800;
const DWELL_SLACK_PX: f32 = 16.0;
const FLYBY_SPEED: f32 = 1500.0;
const HISTORY_MS: u64 = 500;
const INPUT_GRACE_MS: u64 = 1000;
const NEAR_POLL_PX: f32 = 400.0;
const NEAR_POLL_IDLE_MS: u64 = 2000;

pub fn wiggle_stroke_threshold(display_diagonal: f32) -> f32 {
    (display_diagonal * 0.014).clamp(12.0, 44.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LureSample {
    pub now_ms: u64,
    pub cursor: Point,
    pub pet: Point,
    pub display_diagonal: f32,
    pub primary_down: bool,
    pub working: bool,
    pub ms_since_click_or_key: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LureMood {
    pub sleepiness: f32,
    pub boredom: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LureEvent {
    pub wiggle: bool,
    pub glance: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InterestBand {
    Ignore,
    Glance,
    Look,
    Stalk,
    Follow,
}

impl InterestBand {
    pub fn of(interest: f32) -> Self {
        match interest {
            i if i >= 0.8 => Self::Follow,
            i if i >= 0.6 => Self::Stalk,
            i if i >= 0.4 => Self::Look,
            i if i >= 0.2 => Self::Glance,
            _ => Self::Ignore,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Stroke {
    low_x: f32,
    high_x: f32,
    direction: f32,
}

#[derive(Clone, Debug, Default)]
pub struct InterestTracker {
    pub interest: f32,
    history: VecDeque<(u64, Point, f32)>,
    stroke: Option<Stroke>,
    reversals: VecDeque<u64>,
    dwell: Option<(u64, Point)>,
    dwell_credited: bool,
    cooldown_until_ms: u64,
}

impl InterestTracker {
    pub fn with_interest(interest: f32) -> Self {
        Self {
            interest: interest.clamp(0.0, 1.0),
            ..Self::default()
        }
    }

    pub fn band(&self) -> InterestBand {
        InterestBand::of(self.interest)
    }

    pub fn reset(&mut self) {
        self.interest = 0.0;
        self.stroke = None;
        self.reversals.clear();
    }

    pub fn on_caught(&mut self, now_ms: u64, cooldown_ms: u64) {
        self.reset();
        self.cooldown_until_ms = now_ms + cooldown_ms;
    }

    fn path_speed(&self, now_ms: u64, cursor: Point) -> f32 {
        let Some(&(then, _, _)) = self.history.front() else {
            return 0.0;
        };
        let elapsed = now_ms.saturating_sub(then);
        if elapsed == 0 {
            return 0.0;
        }
        let mut length = 0.0;
        let mut last: Option<Point> = None;
        for point in self
            .history
            .iter()
            .map(|&(_, point, _)| point)
            .chain(std::iter::once(cursor))
        {
            if let Some(previous) = last {
                length += point.distance_to(previous);
            }
            last = Some(point);
        }
        length * 1000.0 / elapsed as f32
    }

    fn reversed(&mut self, x: f32, threshold: f32) -> bool {
        let stroke = self.stroke.get_or_insert(Stroke {
            low_x: x,
            high_x: x,
            direction: 0.0,
        });
        stroke.low_x = stroke.low_x.min(x);
        stroke.high_x = stroke.high_x.max(x);
        let rose = x - stroke.low_x >= threshold;
        let fell = stroke.high_x - x >= threshold;
        let turned = match stroke.direction {
            d if d > 0.0 => fell,
            d if d < 0.0 => rose,
            _ => false,
        };
        if turned || (stroke.direction == 0.0 && (rose || fell)) {
            stroke.direction = if turned {
                -stroke.direction
            } else if rose {
                1.0
            } else {
                -1.0
            };
            stroke.low_x = x;
            stroke.high_x = x;
        }
        if stroke.direction > 0.0 {
            stroke.low_x = stroke.high_x;
        } else if stroke.direction < 0.0 {
            stroke.high_x = stroke.low_x;
        }
        turned
    }

    pub fn observe(&mut self, sample: &LureSample, mood: LureMood) -> LureEvent {
        let now = sample.now_ms;
        let last = self.history.back().copied();
        let dt_ms = last.map_or(0, |(then, _, _)| now.saturating_sub(then));
        self.interest *= 0.5f32.powf(dt_ms as f32 / HALF_LIFE_MS);
        if self.interest < 0.001 {
            self.interest = 0.0;
        }
        while self
            .history
            .front()
            .is_some_and(|&(then, _, _)| now.saturating_sub(then) > HISTORY_MS)
            && self.history.len() > 1
        {
            self.history.pop_front();
        }
        let distance = sample.cursor.distance_to(sample.pet);
        let near = distance <= LURE_RADIUS_PX;
        let speed = self.path_speed(now, sample.cursor);
        let reference_distance = self.history.front().map(|&(_, _, d)| d);
        self.history.push_back((now, sample.cursor, distance));

        let recent_input = sample
            .ms_since_click_or_key
            .is_some_and(|ms| ms < INPUT_GRACE_MS);
        let cooling = now < self.cooldown_until_ms;
        let gain = ((1.0 - 0.4 * mood.sleepiness.clamp(0.0, 1.0))
            * (1.0 + 0.4 * mood.boredom.clamp(0.0, 1.0)))
        .clamp(0.6, 1.4);
        let mut event = LureEvent {
            wiggle: false,
            glance: near && speed > FLYBY_SPEED,
        };

        if !near || sample.primary_down || recent_input || cooling {
            self.stroke = None;
            self.reversals.clear();
        } else {
            let threshold = wiggle_stroke_threshold(sample.display_diagonal);
            if self.reversed(sample.cursor.x, threshold) {
                self.reversals.push_back(now);
            }
            while self
                .reversals
                .front()
                .is_some_and(|&then| now.saturating_sub(then) > WIGGLE_WINDOW_MS)
            {
                self.reversals.pop_front();
            }
            if self.reversals.len() >= WIGGLE_REVERSALS {
                self.reversals.clear();
                self.interest += WIGGLE_GAIN * gain;
                event.wiggle = true;
            }
        }

        let still = near
            && !sample.working
            && !sample.primary_down
            && self
                .dwell
                .is_some_and(|(_, at)| at.distance_to(sample.cursor) <= DWELL_SLACK_PX);
        if still {
            let since = self.dwell.map_or(now, |(since, _)| since);
            if !self.dwell_credited && !cooling && now.saturating_sub(since) >= DWELL_MS {
                self.interest += DWELL_GAIN * gain;
                self.dwell_credited = true;
            }
        } else {
            self.dwell = (near && !sample.working).then_some((now, sample.cursor));
            self.dwell_credited = false;
        }

        let approaching = reference_distance.is_some_and(|d| d - distance >= APPROACH_MIN_PX);
        if near
            && !sample.working
            && !sample.primary_down
            && !cooling
            && approaching
            && speed < APPROACH_MAX_SPEED
        {
            let seconds = dt_ms.min(HISTORY_MS) as f32 / 1000.0;
            self.interest += APPROACH_GAIN_PER_S * seconds * gain;
        }
        self.interest = self.interest.clamp(0.0, 1.0);
        event
    }
}

pub fn recommended_cursor_poll_hz(
    hidden: bool,
    action: ActionKind,
    cursor_dist_px: f32,
    cursor_idle_ms: u64,
) -> u16 {
    use ActionKind::*;
    if hidden {
        return 0;
    }
    let base = match action {
        Sleep => 2,
        Sit | DangleLegs | Hang | Peek | Stand | Loaf | Stretch => 5,
        LookAt | PawTap => 15,
        Walk | Run | Jump | Land | Climb | Splat | Startle | Fly => 10,
        Stalk | GrabStart | HoldScruff | HoldArmpits | HoldBelly | HoldBottom | Squirm => 60,
    };
    if cursor_dist_px <= NEAR_POLL_PX && cursor_idle_ms <= NEAR_POLL_IDLE_MS {
        base.max(30)
    } else {
        base
    }
}
