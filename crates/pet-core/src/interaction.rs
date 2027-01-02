use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};

pub const WORKING_WINDOW_MS: u64 = 3000;
pub const HOVER_DWELL_MS: u64 = 400;
pub const PASSTHROUGH_WINDOW_MS: u64 = 3000;
pub const DRAG_THRESHOLD_PX: f32 = 6.0;
const NUDGE_WIDTHS: f32 = 1.1;
const EDGE_SLACK_PX: f32 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorShape {
    #[default]
    Default,
    Hand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gesture {
    Pet,
    Pending,
    Poke,
    Lift,
}

pub fn classify_gesture(pressed: bool, released: bool, moved_px: f32) -> Gesture {
    match (pressed, moved_px > DRAG_THRESHOLD_PX, released) {
        (false, _, _) => Gesture::Pet,
        (true, true, _) => Gesture::Lift,
        (true, false, true) => Gesture::Poke,
        (true, false, false) => Gesture::Pending,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuardFrame {
    pub now_ms: u64,
    pub over_pet: bool,
    pub modifier_down: bool,
    pub modifier_override_enabled: bool,
    pub direct_grab: bool,
    pub touching_pet: bool,
    pub hidden: bool,
    pub topology_changed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuardDecision {
    pub input_window_enabled: bool,
    pub cursor_shape: CursorShape,
    pub working: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InteractionGuard {
    last_input_ms: Option<u64>,
    last_key_ms: Option<u64>,
    hover_since_ms: Option<u64>,
    passthrough: VecDeque<u64>,
    pub(crate) petting: Petting,
    pub(crate) last_tap: Option<(u64, Point)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum Petting {
    #[default]
    Idle,
    Stroke {
        at: u64,
        left: f32,
        right: f32,
    },
    Return {
        at: u64,
        tip: f32,
        direction: f32,
    },
    Enjoy(u64),
}

impl Petting {
    pub fn sample(&mut self, now: u64, x: Option<f32>, size: f32) -> Option<(f32, bool)> {
        if let Self::Enjoy(at) = *self {
            let elapsed = now.saturating_sub(at);
            if elapsed < 800 {
                return Some((elapsed as f32 / 800., false));
            }
            *self = Self::Idle;
        }
        let Some(x) = x else {
            *self = Self::Idle;
            return None;
        };
        let span = size * 0.16;
        *self = match *self {
            Self::Stroke { at, left, right } if now - at <= 750 => {
                let at = if left == right { now } else { at };
                let (left, right) = (left.min(x), right.max(x));
                if right - left >= span {
                    Self::Return {
                        at,
                        tip: x,
                        direction: if x == right { 1. } else { -1. },
                    }
                } else {
                    Self::Stroke { at, left, right }
                }
            }
            Self::Return { at, tip, direction } if now - at <= 750 => {
                let distance = (tip - x) * direction;
                if distance >= span {
                    *self = Self::Enjoy(now);
                    return Some((0., true));
                }
                Self::Return {
                    at,
                    tip: if distance < 0. { x } else { tip },
                    direction,
                }
            }
            _ => Self::Stroke {
                at: now,
                left: x,
                right: x,
            },
        };
        None
    }
}

fn within(since: Option<u64>, now_ms: u64, window_ms: u64) -> bool {
    since.is_some_and(|then| now_ms.saturating_sub(then) < window_ms)
}

impl InteractionGuard {
    pub(crate) fn cancel_pointer(&mut self) {
        self.hover_since_ms = None;
        self.last_tap = None;
        self.passthrough.clear();
        self.petting = Petting::default();
    }

    pub fn note_click(&mut self, now_ms: u64) {
        self.last_tap = None;
        self.last_input_ms = Some(now_ms);
    }

    pub fn note_key(&mut self, now_ms: u64) {
        self.last_tap = None;
        self.last_input_ms = Some(now_ms);
        self.last_key_ms = Some(now_ms);
    }

    pub fn ms_since_input(&self, now_ms: u64) -> Option<u64> {
        self.last_input_ms.map(|then| now_ms.saturating_sub(then))
    }

    pub fn is_working(&self, now_ms: u64) -> bool {
        within(self.last_input_ms, now_ms, WORKING_WINDOW_MS)
    }

    pub fn is_typing(&self, now_ms: u64) -> bool {
        within(self.last_key_ms, now_ms, WORKING_WINDOW_MS)
    }

    pub fn evaluate(&mut self, frame: GuardFrame) -> GuardDecision {
        let working = self.is_working(frame.now_ms);
        let reachable = frame.over_pet && !frame.hidden && !frame.topology_changed;
        self.hover_since_ms = if reachable {
            self.hover_since_ms.or(Some(frame.now_ms))
        } else {
            None
        };
        let dwelled = self
            .hover_since_ms
            .is_some_and(|since| frame.now_ms.saturating_sub(since) >= HOVER_DWELL_MS);
        let overridden = frame.modifier_down && frame.modifier_override_enabled;
        let direct = frame.direct_grab && !self.is_typing(frame.now_ms);
        let hovering = reachable && (overridden || direct || (dwelled && !working));
        let holding = frame.touching_pet && !frame.hidden && !frame.topology_changed;
        let enabled = hovering || holding;
        GuardDecision {
            input_window_enabled: enabled,
            cursor_shape: if enabled {
                CursorShape::Hand
            } else {
                CursorShape::Default
            },
            working,
        }
    }

    pub fn next_deadline_ms(&self, now_ms: u64) -> Option<u64> {
        let since = self.hover_since_ms?;
        let dwell = since + HOVER_DWELL_MS;
        let quiet = self.last_input_ms.map(|then| then + WORKING_WINDOW_MS);
        [Some(dwell), quiet]
            .into_iter()
            .flatten()
            .filter(|&at| at > now_ms)
            .min()
    }

    pub fn passthrough_click(
        &mut self,
        now_ms: u64,
        cursor: Point,
        pet: Point,
        pet_width: f32,
        work_area: Rect,
    ) -> Option<Point> {
        self.passthrough.push_back(now_ms);
        while self
            .passthrough
            .front()
            .is_some_and(|&then| now_ms.saturating_sub(then) > PASSTHROUGH_WINDOW_MS)
        {
            self.passthrough.pop_front();
        }
        if self.passthrough.len() < 2 {
            return None;
        }
        self.passthrough.clear();
        let offset = pet_width * NUDGE_WIDTHS;
        let low = work_area.left() + pet_width / 2.0;
        let high = work_area.right() - pet_width / 2.0;
        let away = if cursor.x > pet.x {
            -1.0
        } else if cursor.x < pet.x || pet.x < work_area.center().x {
            1.0
        } else {
            -1.0
        };
        let preferred = pet.x + away * offset;
        let x = if (low..=high).contains(&preferred) {
            preferred
        } else {
            (pet.x - away * offset).clamp(low.min(high), high.max(low))
        };
        Some(Point::new(x, pet.y))
    }
}

pub fn inside_window_interior(point: Point, window: &Rect) -> bool {
    point.x > window.left() + EDGE_SLACK_PX
        && point.x < window.right() - EDGE_SLACK_PX
        && point.y > window.top() + EDGE_SLACK_PX
        && point.y < window.bottom() - EDGE_SLACK_PX
}

pub fn path_crosses_interior(from: Point, to: Point, window: &Rect) -> bool {
    let steps = (from.distance_to(to) / 8.0).ceil().max(1.0) as u32;
    (1..=steps).any(|step| {
        let t = step as f32 / steps as f32;
        let point = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        inside_window_interior(point, window)
    })
}

pub fn typing_vacate_target(
    pet: Point,
    window: &Rect,
    work_area: &Rect,
    pet_size: f32,
) -> Option<Point> {
    if !inside_window_interior(pet, window) {
        return None;
    }
    let half = pet_size / 2.0;
    let fits = |point: &Point| {
        point.x >= work_area.left() + half
            && point.x <= work_area.right() - half
            && point.y >= work_area.top() + pet_size
            && point.y <= work_area.bottom()
    };
    let taskbar = Point::new(pet.x, work_area.bottom());
    [
        Point::new(window.left(), pet.y),
        Point::new(window.right(), pet.y),
        Point::new(pet.x, window.top()),
        Point::new(pet.x, window.bottom()),
        taskbar,
    ]
    .into_iter()
    .filter(|point| fits(point) && !inside_window_interior(*point, window))
    .min_by(|a, b| pet.distance_to(*a).total_cmp(&pet.distance_to(*b)))
    .or(Some(taskbar))
}
