use serde::{Deserialize, Serialize};

use crate::engine::Rng64;

pub const BLEND_MS: u32 = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundCue {
    Stroke(crate::PetSpecies),
    PawTap(crate::PetSpecies),
    Grab(crate::PetSpecies),
    Land,
    Summon,
    FocusDone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ActionKind {
    Walk,
    Run,
    Jump,
    Land,
    Climb,
    Splat,
    Sit,
    DangleLegs,
    Hang,
    Peek,
    #[default]
    Stand,
    Loaf,
    Sleep,
    Stretch,
    LookAt,
    Stalk,
    PawTap,
    Startle,
    GrabStart,
    HoldScruff,
    HoldArmpits,
    HoldBelly,
    HoldBottom,
    Squirm,
    Fly,
}

impl ActionKind {
    pub const ALL: [ActionKind; 25] = [
        Self::Walk,
        Self::Run,
        Self::Jump,
        Self::Land,
        Self::Climb,
        Self::Splat,
        Self::Sit,
        Self::DangleLegs,
        Self::Hang,
        Self::Peek,
        Self::Stand,
        Self::Loaf,
        Self::Sleep,
        Self::Stretch,
        Self::LookAt,
        Self::Stalk,
        Self::PawTap,
        Self::Startle,
        Self::GrabStart,
        Self::HoldScruff,
        Self::HoldArmpits,
        Self::HoldBelly,
        Self::HoldBottom,
        Self::Squirm,
        Self::Fly,
    ];

    pub fn is_movement(self) -> bool {
        matches!(
            self,
            Self::Walk | Self::Run | Self::Jump | Self::Land | Self::Climb | Self::Splat
        )
    }

    pub fn is_stride_locked(self) -> bool {
        matches!(self, Self::Walk | Self::Run | Self::Climb | Self::Stalk)
    }

    pub fn is_rest(self) -> bool {
        matches!(
            self,
            Self::Sit
                | Self::DangleLegs
                | Self::Hang
                | Self::Peek
                | Self::Stand
                | Self::Loaf
                | Self::Sleep
                | Self::LookAt
        )
    }

    pub fn is_held(self) -> bool {
        matches!(
            self,
            Self::GrabStart
                | Self::HoldScruff
                | Self::HoldArmpits
                | Self::HoldBelly
                | Self::HoldBottom
                | Self::Squirm
        )
    }

    pub fn base_priority(self) -> InterruptPriority {
        match self {
            Self::Fly => InterruptPriority::Hold,
            _ if self.is_held() => InterruptPriority::Hold,
            Self::Startle | Self::Splat => InterruptPriority::FallStartle,
            _ => InterruptPriority::Autonomous,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovementMode {
    Floor,
    #[default]
    Perch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Facing {
    Left,
    #[default]
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InterruptPriority {
    #[default]
    Autonomous,
    Lure,
    Summon,
    FallStartle,
    Hold,
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlendState {
    pub from_action: ActionKind,
    pub from_phase: f32,
    pub to_action: ActionKind,
    pub elapsed_ms: u32,
    pub duration_ms: u32,
}

impl BlendState {
    pub fn weight(&self) -> f32 {
        if self.duration_ms == 0 {
            return 1.0;
        }
        (self.elapsed_ms as f32 / self.duration_ms as f32).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayMicroMotion {
    pub blink_amount: f32,
    pub ear_twitch: f32,
    pub tail_flick: f32,
    pub head_yaw: f32,
    /// Transient rig controls. The wire frame already contains the projected geometry.
    #[serde(skip)]
    pub tracking: crate::TrackingPose,
    #[serde(skip)]
    pub support_lag: crate::Point,
    #[serde(skip)]
    pub secondary: crate::SecondaryPose,
    #[serde(skip)]
    pub variation: crate::MotionVariant,
    #[serde(skip)]
    pub from_variation: crate::MotionVariant,
    pub active: bool,
}

#[derive(Clone, Copy, Debug)]
struct Burst {
    start_ms: u64,
    end_ms: u64,
    kind: u32,
}

#[derive(Clone, Debug, Default)]
pub struct MicroMotionScheduler {
    next_ms: Option<u64>,
    burst: Option<Burst>,
}

#[derive(Clone, Copy, Debug)]
pub struct MicroWindow {
    pub now_ms: u64,
    pub rest_until_ms: u64,
    pub sleeping: bool,
    pub interval_scale: f32,
}

impl MicroMotionScheduler {
    fn interval(window: &MicroWindow, rng: &mut Rng64) -> u64 {
        let (low, high) = if window.sleeping {
            (8_000.0, 12_000.0)
        } else {
            (4_000.0, 10_000.0)
        };
        (rng.range_f32(low, high) * window.interval_scale) as u64
    }

    pub fn next_wake_ms(&self) -> Option<u64> {
        self.burst.map(|b| b.end_ms).or(self.next_ms)
    }

    pub fn is_active(&self) -> bool {
        self.burst.is_some()
    }

    pub(crate) fn can_gesture(&self) -> bool {
        self.burst.is_some_and(|b| b.end_ms - b.start_ms >= 600)
    }

    /// Start and end a rest gesture at the same neutral pose, even after a long sleep.
    pub(crate) fn phase(&self, now_ms: u64, gesture: bool) -> f32 {
        let Some(burst) = self.burst else { return 0.0 };
        let t = (now_ms.saturating_sub(burst.start_ms) as f32
            / (burst.end_ms - burst.start_ms) as f32)
            .min(1.0);
        // A whole gesture eases each of its own beats independently.
        if gesture {
            t
        } else {
            t * t * (3.0 - 2.0 * t)
        }
    }

    pub fn stop(&mut self, now_ms: u64) -> Option<(u64, u64)> {
        self.next_ms = None;
        self.burst
            .take()
            .map(|b| (b.start_ms, now_ms.min(b.end_ms)))
    }

    pub fn tick(
        &mut self,
        window: MicroWindow,
        rng: &mut Rng64,
        allow: impl FnOnce(u64) -> bool,
    ) -> (OverlayMicroMotion, Option<(u64, u64)>) {
        let now = window.now_ms;
        let mut finished = None;
        if let Some(burst) = self.burst {
            if now >= burst.end_ms {
                finished = Some((burst.start_ms, now));
                self.burst = None;
                self.next_ms = Some(now + Self::interval(&window, rng));
            }
        }
        match self.next_ms {
            None => self.next_ms = Some(now + Self::interval(&window, rng)),
            Some(next) if self.burst.is_none() && now >= next => {
                let duration = 200 + rng.next_u64() % 801;
                if now + duration <= window.rest_until_ms && allow(duration) {
                    self.burst = Some(Burst {
                        start_ms: now,
                        end_ms: now + duration,
                        kind: (rng.next_u64() % 4) as u32,
                    });
                } else {
                    self.next_ms = Some(now + Self::interval(&window, rng));
                }
            }
            Some(_) => {}
        }
        let Some(burst) = self.burst else {
            return (OverlayMicroMotion::default(), finished);
        };
        let progress = (now - burst.start_ms) as f32 / (burst.end_ms - burst.start_ms) as f32;
        let wave = (progress * std::f32::consts::PI).sin().max(0.0);
        let mut overlay = OverlayMicroMotion {
            active: true,
            ..OverlayMicroMotion::default()
        };
        match burst.kind {
            0 => {
                let t = ((now - burst.start_ms) as f32 / 200.0).min(1.0);
                overlay.blink_amount = (t * std::f32::consts::PI).sin().max(0.0).powi(2);
            }
            1 => overlay.ear_twitch = wave,
            2 => overlay.tail_flick = wave,
            _ if window.sleeping => overlay.ear_twitch = wave * 0.5,
            _ => overlay.head_yaw = wave,
        }
        (overlay, finished)
    }
}
