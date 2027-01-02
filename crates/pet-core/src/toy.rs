use serde::{Deserialize, Serialize};

use crate::engine::Rng64;
use crate::geometry::{Point, Rect};

const MAX_TOY_LIFETIME_MS: u64 = 12_000;
const CAUGHT_LIFETIME_MS: u64 = 1_200;
const GRAVITY: f32 = 820.0;
const FLOOR_RESTITUTION: f32 = 0.56;
const WALL_RESTITUTION: f32 = 0.68;
const MAX_STEP_S: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToyState {
    pub position: Point,
    pub velocity: Point,
    pub radius: f32,
    pub rotation: f32,
    pub expires_at_ms: u64,
    pub caught: bool,
}

impl ToyState {
    pub fn spawn(origin: Point, area: Rect, size_px: f32, now_ms: u64, rng: &mut Rng64) -> Self {
        let radius = (size_px * 0.14).clamp(11.0, 26.0);
        let x = origin.x.clamp(
            area.left() + radius,
            (area.right() - radius).max(area.left() + radius),
        );
        let y = origin.y.clamp(
            area.top() + radius,
            (area.bottom() - radius).max(area.top() + radius),
        );
        let dir = if x > area.center().x { -1.0 } else { 1.0 };
        let vx = dir * rng.range_f32(190.0, 310.0);
        let vy = -rng.range_f32(180.0, 260.0);
        Self {
            position: Point::new(x, y),
            velocity: Point::new(vx, vy),
            radius,
            rotation: 0.0,
            expires_at_ms: now_ms.saturating_add(MAX_TOY_LIFETIME_MS),
            caught: false,
        }
    }

    pub fn step(&mut self, dt_ms: u64, area: Rect) {
        let dt = (dt_ms as f32 / 1000.0).min(MAX_STEP_S);
        if dt <= 0.0 {
            return;
        }
        self.velocity.y += GRAVITY * dt;
        self.position.x += self.velocity.x * dt;
        self.position.y += self.velocity.y * dt;

        let min_x = area.left() + self.radius;
        let max_x = (area.right() - self.radius).max(min_x);
        if self.position.x < min_x {
            self.position.x = min_x;
            self.velocity.x = self.velocity.x.abs() * WALL_RESTITUTION;
        } else if self.position.x > max_x {
            self.position.x = max_x;
            self.velocity.x = -self.velocity.x.abs() * WALL_RESTITUTION;
        }

        let floor_y = (area.bottom() - self.radius).max(area.top() + self.radius);
        if self.position.y >= floor_y {
            self.position.y = floor_y;
            if self.velocity.y.abs() > 55.0 {
                self.velocity.y = -self.velocity.y.abs() * FLOOR_RESTITUTION;
            } else {
                self.velocity.y = 0.0;
            }
            let friction = (0.94_f32).powf(dt * 60.0);
            self.velocity.x *= friction;
            if self.velocity.x.abs() < 6.0 {
                self.velocity.x = 0.0;
            }
        }
        self.rotation += self.velocity.x * dt / self.radius.max(1.0);
    }

    pub fn bat(&mut self, from_x: f32, now_ms: u64) {
        if self.caught {
            return;
        }
        let dir = if self.position.x >= from_x { 1.0 } else { -1.0 };
        self.velocity.x = dir * 185.0;
        self.velocity.y = -205.0;
        self.caught = true;
        self.expires_at_ms = self
            .expires_at_ms
            .min(now_ms.saturating_add(CAUGHT_LIFETIME_MS));
    }

    pub fn bounds(&self) -> Rect {
        let side = self.radius * 2.0 + 8.0;
        Rect::new(
            self.position.x - side * 0.5,
            self.position.y - side * 0.5,
            side,
            side,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toy_bounces_stays_inside_work_area_and_shortens_lifetime_when_batted() {
        let area = Rect::new(0.0, 0.0, 800.0, 600.0);
        let mut rng = Rng64::new(42);
        let mut toy = ToyState::spawn(Point::new(100.0, 520.0), area, 160.0, 1_000, &mut rng);
        for _ in 0..120 {
            toy.step(16, area);
            assert!(toy.position.x >= area.left() + toy.radius - 0.1);
            assert!(toy.position.x <= area.right() - toy.radius + 0.1);
            assert!(toy.position.y <= area.bottom() - toy.radius + 0.1);
        }
        toy.bat(toy.position.x - 20.0, 3_000);
        assert!(toy.caught);
        assert_eq!(toy.expires_at_ms, 4_200);
    }
}
