use crate::{Facing, Point};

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
