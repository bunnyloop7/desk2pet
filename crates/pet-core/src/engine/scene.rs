use super::*;
use crate::windows::occludes;

const BEAT_MS: u64 = 864;
const PAUSE_MS: u64 = 224;
const INSPECT_MS: u64 = BEAT_MS * 2 + PAUSE_MS;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cue {
    Bar(Rect),
    Rim,
    Box(Rect),
    Pointed,
    Nearby,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Scene {
    hover: Option<(Cue, Point, u64)>,
    sway: Option<(u64, Point)>,
    query_at: Option<u64>,
    cooldown: u64,
    last_focus: Option<Point>,
    pub(super) last_jump: u64,
    pub(super) interior: bool,
    pub(super) contact: Option<SurfaceKind>,
    pub(super) focus: Option<Point>,
    pub(super) reach: bool,
}

impl Scene {
    pub(super) fn remember(&mut self, now: u64, focus: Point) {
        self.cooldown = now + 18_000;
        self.last_focus = Some(focus);
        self.last_jump = now;
    }
    pub(super) fn support_lag(&mut self, now: u64, shift: Point) -> Point {
        let (at, previous) = self.sway.unwrap_or_default();
        let retain = (-(now.saturating_sub(at) as f32) / 65.0).exp2();
        let lag = Point::new(
            (retain * previous.x - shift.x).clamp(-1.0, 1.0),
            (retain * previous.y - shift.y).clamp(-1.0, 1.0),
        );
        self.sway = (lag.x.abs().max(lag.y.abs()) > 0.008).then_some((now, lag));
        self.sway.map_or(Point::default(), |(_, p)| p)
    }

    pub(super) fn forget_hover(&mut self) {
        self.hover = None;
        self.query_at = None;
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        self.hover.map(|(_, _, at)| at).filter(|&at| at != 0)
    }
}

impl PetEngine {
    pub(super) fn balance(&mut self, dx: f32, dy: f32) -> Point {
        if self.perch.is_none()
            || self.config.reduced_motion
            || !matches!(
                self.action,
                ActionKind::Stand | ActionKind::Sit | ActionKind::LookAt | ActionKind::DangleLegs
            )
        {
            self.scene.sway = None;
            return Point::default();
        }
        let span = (self.config.size_px * 0.20).max(1.0);
        self.scene
            .support_lag(self.now_ms, Point::new(dx / span, dy / span))
    }

    pub(super) fn can_explore(&self) -> bool {
        self.now_ms.saturating_sub(self.scene.last_jump) >= 75_000
            && self
                .allowed_displays()
                .iter()
                .any(|d| d.dock_rect.is_some())
            && !self.config.on_battery
            && !self.config.reduced_motion
            && self.config.liveliness != Liveliness::Quiet
            && self.config.activity_range != ActivityRange::Quiet
            && !self.guard.is_working(self.now_ms)
            && circadian_bias(self.local_hour).sleepy == 0.0
    }

    pub fn inspection(&self) -> Option<(Point, f32)> {
        Some((self.scene.focus?, self.inspection_phase()?))
    }

    pub(super) fn inspection_phase(&self) -> Option<f32> {
        let elapsed = self.now_ms.saturating_sub(self.started_ms);
        (self.scene.focus.is_some() && self.action == ActionKind::Sit && elapsed < INSPECT_MS).then(
            || {
                let pause = elapsed.saturating_sub(BEAT_MS).min(PAUSE_MS);
                (elapsed - pause) as f32 / (BEAT_MS * 2) as f32
            },
        )
    }

    pub(super) fn inspection_resume(&self) -> Option<u64> {
        (self.inspection_phase() == Some(0.5)).then_some(self.started_ms + BEAT_MS + PAUSE_MS)
    }

    fn cue(&self, input: &PetInput) -> Option<Cue> {
        if self.turn.background
            || self.turn.wait
            || self.turn.window_busy
            || self.scene.contact.is_some()
            || self.click_through
            || self.config.reduced_motion
            || self.hold.is_some()
            || self.press.is_some()
            || input.primary_down
            || input.input_lost
            || self.asleep()
            || self.bounds().contains(self.cursor)
            || self.guard.is_typing(self.now_ms)
            || input.resumed_from_sleep
            || input.displays_changed.is_some()
            || self.avoid_until_ms > self.now_ms
            || input.summon
            || !input.commands.is_empty()
        {
            return None;
        }
        let pointed = input.shift_down && self.config.modifier_override_enabled;
        if !pointed
            && (self.config.on_battery
                || self.guard.is_working(self.now_ms)
                || self.config.activity_range == ActivityRange::Quiet
                || self.config.liveliness == Liveliness::Quiet)
        {
            return None;
        }
        let display = self
            .allowed_displays()
            .iter()
            .find(|d| d.frame.contains(self.cursor))?;
        if let Some(bar) = display.dock_rect.filter(|r| r.contains(self.cursor)) {
            return Some(Cue::Bar(bar));
        }
        if let Some(panel) = input.pointed_box.filter(|p| p.contains(self.cursor)) {
            return Some(Cue::Box(panel));
        }
        if let Some(active) = input.active_window.filter(|w| w.contains(self.cursor)) {
            if self.cursor.y - active.top() < 26.0
                && active.top() >= display.work_area.top() + self.config.size_px
            {
                return Some(Cue::Rim);
            }
            if pointed {
                return Some(Cue::Pointed);
            }
            if self.center().distance_to(self.cursor) < self.config.size_px * 1.9 {
                return Some(Cue::Nearby);
            }
        }
        None
    }

    pub(super) fn notice_surroundings(&mut self, input: &PetInput) {
        let Some(cue) = self.cue(input) else {
            self.scene.forget_hover();
            return;
        };
        let now = self.now_ms;
        let changed = self
            .scene
            .hover
            .is_none_or(|(kind, p, _)| kind != cue || p.distance_to(self.cursor) > 9.0);
        if changed {
            self.scene.query_at = None;
            let dwell = match cue {
                Cue::Nearby => 1_240,
                Cue::Bar(_) => 850,
                Cue::Rim => 1_200,
                _ => 620,
            };
            self.scene.hover = Some((cue, self.cursor, now + dwell));
        }
        let Some(at) = self.scene.deadline() else {
            return;
        };
        if now < at {
            return;
        }
        let explicit = matches!(cue, Cue::Box(_) | Cue::Pointed)
            || (input.shift_down && self.config.modifier_override_enabled);
        let redirect = explicit && matches!(self.action, ActionKind::Walk | ActionKind::Run);
        if !(self.action.is_rest() || redirect)
            || self.current_priority() > InterruptPriority::Autonomous
                && !(cue == Cue::Pointed
                    && self.action.is_rest()
                    && self.priority == InterruptPriority::Summon)
            || self.following
            || self.perch_wanted
            || self.scene.cooldown > now
                && (!explicit
                    || self
                        .scene
                        .last_focus
                        .is_some_and(|p| p.distance_to(self.cursor) <= 12.0))
        {
            self.scene.hover = Some((cue, self.cursor, 0));
            return;
        }
        if matches!(cue, Cue::Box(_) | Cue::Pointed | Cue::Rim) && input.windows.is_none() {
            if self.scene.query_at.is_none() {
                self.requests.push(ShellRequest::QueryWindowList);
                self.scene.query_at = Some(now);
            }
            if now.saturating_sub(self.scene.query_at.unwrap()) < 400 {
                return;
            }
        }
        self.scene.hover = Some((cue, self.cursor, 0));
        let focus = self.cursor;
        match cue {
            Cue::Box(_) | Cue::Pointed if input.windows.is_some() => self.visit_box(cue, focus),
            Cue::Rim if input.windows.is_some() => self.visit_rim(focus),
            Cue::Bar(bar) => {
                let size = self.config.size_px;
                let across = bar.width > bar.height;
                let side = if self.position.x < focus.x { -1.0 } else { 1.0 };
                let to = if across {
                    let x = (focus.x + side * size * 0.27).clamp(bar.left(), bar.right());
                    Point::new(x, bar.top())
                } else {
                    Point::new(bar.center().x, self.area_at(focus).bottom())
                };
                let to = self.clamp(to);
                if !explicit && self.position.distance_to(to) > size * 5.0 {
                    return;
                }
                self.visit(to, focus, None, false);
            }
            Cue::Nearby
                if matches!(
                    self.action,
                    ActionKind::Stand | ActionKind::Sit | ActionKind::LookAt
                ) && !self.scene.interior =>
            {
                self.visit(self.position, focus, self.perch.clone(), false);
            }
            _ => {}
        }
    }

    fn visit_rim(&mut self, focus: Point) {
        let size = self.config.size_px;
        let Some(edge) = self.surfaces.iter().find(|edge| {
            edge.kind == SurfaceKind::WindowTop
                && edge.headroom_px >= size
                && (0.0..26.0).contains(&(focus.y - edge.anchor_coord))
                && (edge.span_start..=edge.span_end).contains(&focus.x)
        }) else {
            return;
        };
        let Some(window) = self.windows.iter().find(|w| Some(w.id) == edge.window_id) else {
            return;
        };
        let margin = size * 0.25;
        let side = if focus.x > self.position.x { -1.0 } else { 1.0 };
        let x = (focus.x + side * margin).clamp(edge.span_start + margin, edge.span_end - margin);
        let Some((seat, _)) = self.fit_perch(window.bounds, x) else {
            return;
        };
        let perch = Perch {
            window_id: window.id,
            bounds: window.bounds,
            owner: window.owner_name.clone(),
        };
        self.visit(seat, focus, Some(perch), false);
    }

    fn visit_box(&mut self, cue: Cue, focus: Point) {
        let Some(window) = self
            .windows
            .iter()
            .filter(|w| occludes(w) && w.bounds.contains(focus))
            .min_by_key(|w| w.z_order)
        else {
            return;
        };
        if !window.is_regular_app
            || window.bounds.width < MIN_PERCH_WIDTH
            || window.bounds.height < MIN_PERCH_HEIGHT
            || self
                .config
                .excluded_apps
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&window.owner_name))
        {
            return;
        }
        let bounds = window.bounds;
        if cue == Cue::Pointed {
            let kind = if bounds.bottom() - focus.y <= 16.0 {
                Some(SurfaceKind::WindowBottom)
            } else if focus.x - bounds.left() <= 16.0 {
                Some(SurfaceKind::WindowLeft)
            } else if bounds.right() - focus.x <= 16.0 {
                Some(SurfaceKind::WindowRight)
            } else {
                None
            };
            if let Some(kind) = kind {
                self.visit_edge(window.id, kind, focus);
                return;
            }
        }
        let panel = match cue {
            Cue::Box(panel)
                if panel.left() >= bounds.left()
                    && panel.right() <= bounds.right()
                    && panel.bottom() <= bounds.bottom() =>
            {
                panel
            }
            Cue::Pointed => Rect::new(bounds.x, focus.y, bounds.width, bounds.bottom() - focus.y),
            _ => return,
        };
        let size = self.config.size_px;
        let side = if self.position.x < focus.x { -1.0 } else { 1.0 };
        let x = focus.x + side * size * 0.26;
        if panel.top() < bounds.top() + 26.0 || panel.width < size * 0.60 {
            return;
        }
        let seat = Point::new(
            x.clamp(panel.left() + size * 0.25, panel.right() - size * 0.25),
            panel.top(),
        );
        let seat = self.clamp(seat);
        if (seat.y - panel.top()).abs() > 1.0
            || !panel.contains(seat)
            || self
                .windows
                .iter()
                .any(|w| w.z_order < window.z_order && occludes(w) && w.bounds.contains(seat))
        {
            return;
        }
        let perch = Perch {
            window_id: window.id,
            bounds: Rect::new(bounds.x, seat.y, bounds.width, bounds.height),
            owner: window.owner_name.clone(),
        };
        self.visit(seat, focus, Some(perch), true);
    }

    pub(super) fn visit(&mut self, to: Point, focus: Point, perch: Option<Perch>, interior: bool) {
        let distance = self.position.distance_to(to);
        let same_support = self.perch.as_ref().map(|p| p.window_id)
            == perch.as_ref().map(|p| p.window_id)
            && self.scene.interior == interior;
        let mut steps = if distance <= 1.0 {
            Vec::new()
        } else if (self.position.y - to.y).abs() < 1.0 && same_support {
            let gait = if distance > self.config.size_px {
                ActionKind::Run
            } else {
                ActionKind::Walk
            };
            vec![self.travel(gait, InterruptPriority::Autonomous, to)]
        } else {
            let duration = ((distance / 700.0 * 1000.0) as u64).clamp(350, 1_200);
            let duration = if self.config.reduced_motion {
                duration
            } else {
                duration
                    + match self.config.species {
                        crate::PetSpecies::Cat => 202,
                        crate::PetSpecies::Dog => 159,
                        crate::PetSpecies::Rabbit => 110,
                        crate::PetSpecies::Fox => 176,
                        crate::PetSpecies::Bear => 185,
                        crate::PetSpecies::Hamster => 132,
                    }
            };
            let mut jump = self.jump_steps(to, duration);
            // A tall leap crests just before the feet reach the ledge.
            let rise = (self.position.y - to.y).abs();
            let spare =
                (self.position.y.min(to.y) - self.area_at(to).top() - self.config.size_px).max(0.0);
            jump[0].arc_px = (rise * 0.25) + (self.config.size_px * 0.31).min(spare);
            jump
        };
        if !self.affordable(&steps) {
            return;
        }
        steps.push(Step::still(
            ActionKind::Sit,
            InterruptPriority::Autonomous,
            5_500,
        ));
        if !same_support {
            self.detach();
            if let Some(perch) = perch {
                self.attach(perch);
            }
        } else if let Some(perch) = perch {
            self.perch = Some(perch);
        }
        self.scene.interior = interior;
        self.force(steps);
        if self.action == ActionKind::Jump && !self.config.reduced_motion {
            self.variation = MotionVariant::Spring;
        }
        self.scene.remember(self.now_ms, focus);
        if !self.config.reduced_motion
            && !self.click_through
            && self.micro_budget.allows(
                self.now_ms,
                INSPECT_MS + BUDGET_MARGIN_MS,
                self.config.autonomous_budget_ratio(),
            )
        {
            self.scene.focus = Some(focus);
            self.scene.reach = !self.scene.reach;
            if self.action == ActionKind::Sit {
                self.start_inspection();
            }
        }
    }

    pub(super) fn start_inspection(&mut self) {
        if let Some(point) = self.scene.focus {
            self.face(point.x);
            self.micro_budget
                .record(self.now_ms, self.now_ms + INSPECT_MS);
        }
    }
}
