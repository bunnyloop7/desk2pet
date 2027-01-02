use crate::{Facing, Point};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Emote {
    #[default]
    None,
    Heart(f32),
    SleepZ(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SecondaryPose {
    pub squash: f32,
    pub ear_bounce: f32,
    pub tail_follow: f32,
    pub blush: f32,
    pub emote: Emote,
}

#[derive(Clone, Copy, Debug, Default)]
struct DampedAxis {
    value: f32,
    velocity: f32,
}

impl DampedAxis {
    fn impulse(&mut self, kick: f32) {
        self.velocity = (self.velocity + kick).clamp(-12.0, 12.0);
    }

    fn step(&mut self, dt_s: f32, freq_hz: f32, zeta: f32, limit: f32) -> bool {
        if self.value == 0.0 && self.velocity == 0.0 {
            return false;
        }
        let omega = std::f32::consts::TAU * freq_hz;
        let substeps = 2;
        let h = dt_s / substeps as f32;
        for _ in 0..substeps {
            let accel = -(omega * omega) * self.value - 2.0 * zeta * omega * self.velocity;
            self.velocity += accel * h;
            self.value = (self.value + self.velocity * h).clamp(-limit, limit);
        }
        if self.value.abs() < 0.002 && self.velocity.abs() < 0.015 {
            self.value = 0.0;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SecondaryDynamics {
    last_ms: Option<u64>,
    squash: DampedAxis,
    ear: DampedAxis,
    tail: DampedAxis,
}

impl SecondaryDynamics {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn kick_land(&mut self, strength: f32) {
        let s = strength.clamp(0.2, 1.5);
        self.squash.impulse(4.4 * s);
        self.ear.impulse(5.4 * s);
        self.tail.impulse(-4.2 * s);
    }

    pub(crate) fn kick_takeoff(&mut self) {
        self.squash.impulse(-3.4);
        self.ear.impulse(-3.8);
        self.tail.impulse(3.2);
    }

    pub(crate) fn kick_turn(&mut self, dir: f32) {
        self.ear.impulse(3.4 * dir);
        self.tail.impulse(-4.8 * dir);
    }

    pub(crate) fn kick_tap(&mut self) {
        self.squash.impulse(2.6);
        self.ear.impulse(3.2);
    }

    pub(crate) fn sample(
        &mut self,
        now_ms: u64,
        blush: f32,
        emote: Emote,
    ) -> (SecondaryPose, bool) {
        let dt_ms = self
            .last_ms
            .replace(now_ms)
            .map_or(0, |prev| now_ms.saturating_sub(prev))
            .min(32);
        let dt_s = dt_ms as f32 / 1000.0;
        let moving = if dt_s > 0.0 {
            let a = self.squash.step(dt_s, 4.4, 0.52, 0.22);
            let b = self.ear.step(dt_s, 3.6, 0.44, 0.85);
            let c = self.tail.step(dt_s, 2.8, 0.42, 0.90);
            a || b || c
        } else {
            self.squash.value != 0.0
                || self.squash.velocity != 0.0
                || self.ear.value != 0.0
                || self.ear.velocity != 0.0
                || self.tail.value != 0.0
                || self.tail.velocity != 0.0
        };
        (
            SecondaryPose {
                squash: self.squash.value,
                ear_bounce: self.ear.value,
                tail_follow: self.tail.value,
                blush: blush.clamp(0.0, 1.0),
                emote,
            },
            moving,
        )
    }
}

/// Projected left/right headings in screen space, with the head leading the turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub head: f32,
    pub body: f32,
    pub tail: f32,
}

impl Turn {
    fn toward(facing: Facing) -> Self {
        let side = if facing == Facing::Left { -1.0 } else { 1.0 };
        Self {
            head: side,
            body: side,
            tail: side,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackingPose {
    pub turn: Option<Turn>,
    pub eyes: Point,
    pub head: Point,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tracking {
    last_ms: Option<u64>,
    facing: Facing,
    turn: Option<(u64, Turn)>,
    eyes: Point,
    head: Point,
}

impl Tracking {
    fn heading(&self, now: u64) -> Turn {
        let target = Turn::toward(self.facing);
        let Some((start, from)) = self.turn else {
            return target;
        };
        let elapsed = now.saturating_sub(start) as f32;
        let ease = |a: f32, b: f32, duration: f32| {
            let t = (elapsed / duration).min(1.0);
            a + (b - a) * t * t * (3.0 - 2.0 * t)
        };
        Turn {
            head: ease(from.head, target.head, 170.0),
            body: ease(from.body, target.body, 215.0),
            tail: ease(from.tail, target.tail, 270.0),
        }
    }

    pub(crate) fn sample(
        &mut self,
        now: u64,
        facing: Facing,
        target: Point,
    ) -> (TrackingPose, bool) {
        let last = self.last_ms.replace(now);
        if last.is_none() {
            self.facing = facing;
        }
        // A reversal can arrive half-way through a turn. Continue from the visible pose.
        let heading = self.heading(now);
        if self.facing != facing {
            self.turn = Some((now, heading));
            self.facing = facing;
        }
        if self
            .turn
            .is_some_and(|(start, _)| now.saturating_sub(start) >= 270)
        {
            self.turn = None;
        }
        let dt = now.saturating_sub(last.unwrap_or(now)).min(32) as f32;
        let follow = |point: &mut Point, half_life: f32| {
            let retain = (-dt / half_life).exp2();
            let approach = |from: f32, to: f32| {
                let gap = (from - to) * retain;
                if gap.abs() < 0.005 {
                    to
                } else {
                    to + gap
                }
            };
            point.x = approach(point.x, target.x);
            point.y = approach(point.y, target.y);
        };
        follow(&mut self.eyes, 19.0);
        follow(&mut self.head, 49.0);
        let pose = TrackingPose {
            turn: self.turn.map(|_| heading),
            eyes: self.eyes,
            head: self.head,
        };
        (
            pose,
            self.turn.is_some() || target != self.eyes || target != self.head,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_lead_the_head_and_an_interrupted_turn_keeps_its_position() {
        let mut tracking = Tracking::default();
        let left = Point::new(-1.0, -0.25);
        tracking.sample(0, Facing::Right, Point::default());
        let (start, moving) = tracking.sample(16, Facing::Left, left);
        assert!(moving && start.eyes.x < start.head.x && start.head.x < 0.0);
        assert_eq!(start.turn, Some(Turn::toward(Facing::Right)));
        let pose = tracking.sample(116, Facing::Left, left).0;
        let turn = pose.turn.unwrap();
        assert!(turn.head < 0.0 && turn.head < turn.body && turn.body < turn.tail);
        assert_eq!(tracking.sample(116, Facing::Right, left).0, pose);
        for t in 1..=30 {
            tracking.sample(116 + t * 16, Facing::Right, left);
        }
        let (end, moving) = tracking.sample(620, Facing::Right, left);
        assert!(!moving && end.turn.is_none());
        assert_eq!((end.eyes, end.head), (left, left));
    }
}
