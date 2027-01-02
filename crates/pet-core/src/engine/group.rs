use super::*;
use crate::focus::{FocusCommand, FocusStatus, FocusTimer};
use crate::toy::ToyState;
use crate::PetSpecies;

pub const MAX_PETS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Together {
    Sit,
    Look,
    Sleep,
    FollowTrain,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Turn {
    pub background: bool,
    pub wait: bool,
    destinations: [Option<Point>; MAX_PETS - 1],
    pub window_busy: bool,
    pub partner: Option<Point>,
    pub formation: Option<(Together, Point, Point)>,
}

fn row_gap(size: f32, room: f32, count: usize, sleeping: bool) -> f32 {
    (size * if sleeping { 0.60 } else { 0.90 }).min(room / (count - 1) as f32)
}

const SOUND_COOLDOWN_MS: u64 = 280;

pub struct PetGroup {
    pets: Vec<PetEngine>,
    seeds: Rng64,
    pending: Vec<ShellRequest>,
    together: Option<Together>,
    menu_pet: Option<usize>,
    last_sound_ms: Option<u64>,
    focus_timer: FocusTimer,
    pending_focus: Option<FocusCommand>,
    toy: Option<ToyState>,
    pending_toy: Option<Option<Point>>,
    last_toy_ms: Option<u64>,
}

pub struct GroupFrame {
    pub pets: Vec<StepOutput>,
    pub focus: usize,
    pub focus_timer: Option<FocusStatus>,
    pub toy: Option<ToyState>,
}

impl PetGroup {
    pub fn new(seed: u64, config: PetConfig, displays: Vec<DisplayInfo>) -> Self {
        Self {
            pets: vec![PetEngine::new(seed, config, displays)],
            seeds: Rng64::new(seed),
            pending: vec![],
            together: None,
            menu_pet: None,
            last_sound_ms: None,
            focus_timer: FocusTimer::default(),
            pending_focus: None,
            toy: None,
            pending_toy: None,
            last_toy_ms: None,
        }
    }

    pub fn apply_focus_command(&mut self, command: FocusCommand) {
        self.pending_focus = Some(command);
    }

    pub fn focus_status(&self) -> Option<FocusStatus> {
        self.focus_timer.status()
    }

    pub fn toss_toy(&mut self, origin: Option<Point>) {
        self.pending_toy = Some(origin);
    }

    pub fn toy(&self) -> Option<ToyState> {
        self.toy
    }

    pub fn pets(&self) -> &[PetEngine] {
        &self.pets
    }

    pub fn watched_windows(&self) -> Vec<u64> {
        let mut ids = Vec::new();
        for pet in &self.pets {
            if let Some(perch) = &pet.perch {
                if !ids.contains(&perch.window_id) {
                    ids.push(perch.window_id);
                }
            }
        }
        ids
    }

    pub fn config(&self) -> &PetConfig {
        self.pets[0].config()
    }

    pub fn click_through(&self) -> bool {
        self.pets[0].click_through()
    }

    pub fn set_click_through(&mut self, enabled: bool) {
        for pet in &mut self.pets {
            pet.set_click_through(enabled);
        }
    }

    pub fn set_config(&mut self, config: PetConfig) {
        let growing = self.pets.len() > 1 && config.size_px > self.config().size_px;
        let previous = growing.then(|| self.pets.iter().map(|p| p.position).collect::<Vec<_>>());
        for (i, pet) in self.pets.iter_mut().enumerate() {
            let mut settings = config.clone();
            if i != 0 {
                settings.species = pet.config.species;
            }
            pet.set_config(settings);
        }
        if let Some(previous) = previous {
            self.space_floor_rows(&previous);
        }
    }

    fn space_floor_rows(&mut self, previous: &[Point]) {
        let size = self.config().size_px;
        let mut rows: Vec<(Rect, Vec<usize>)> = Vec::new();
        for (i, pet) in self.pets.iter().enumerate() {
            let area = pet.area_at(pet.position);
            if pet.perch.is_some() || pet.motion.is_some() || pet.position.y != area.bottom() {
                continue;
            }
            if let Some((_, row)) = rows.iter_mut().find(|(a, _)| *a == area) {
                row.push(i);
            } else {
                rows.push((area, vec![i]));
            }
        }
        for (area, mut row) in rows {
            if row.len() < 2 {
                continue;
            }
            row.sort_by(|&a, &b| previous[a].x.total_cmp(&previous[b].x));
            let sleeping = row.iter().all(|&i| {
                let pet = &self.pets[i];
                pet.action == ActionKind::Sleep && pet.turn.partner.is_some()
            });
            let room = (area.width - size).max(0.);
            let gap = row_gap(size, room, row.len(), sleeping);
            let left = area.left() + size.min(area.width) * 0.5;
            let right = left + (room - gap * (row.len() - 1) as f32).max(0.);
            let mut blocks: Vec<(f32, usize)> = Vec::new();
            for (rank, &i) in row.iter().enumerate() {
                let mut start = previous[i].x - gap * rank as f32;
                let mut count = 1;
                while let Some(&(x, n)) = blocks.last() {
                    if x <= start {
                        break;
                    }
                    blocks.pop();
                    start += (x - start) * n as f32 / (n + count) as f32;
                    count += n;
                }
                blocks.push((start, count));
            }
            let mut rank = 0;
            for (start, count) in blocks {
                for &i in &row[rank..rank + count] {
                    self.pets[i].position.x = start.clamp(left, right) + rank as f32 * gap;
                    rank += 1;
                }
            }
            for &i in &row {
                if let Some(other) = self.pets[i].turn.partner {
                    if let Some(&j) = row.iter().find(|&&j| previous[j].x == other.x && j != i) {
                        self.pets[i].turn.partner = Some(Point::new(
                            self.pets[j].position.x,
                            area.bottom() - size * 0.56,
                        ));
                    }
                }
            }
        }
    }

    pub fn add(&mut self, species: PetSpecies) -> bool {
        if self.pets.len() >= MAX_PETS {
            return false;
        }
        let first = &self.pets[0];
        let mut pet = PetEngine::new(
            self.seeds.next_u64(),
            PetConfig {
                species,
                ..first.config.clone()
            },
            first.displays.clone(),
        );
        pet.fullscreen = first.fullscreen.clone();
        pet.hidden = first.hidden;
        pet.click_through = first.click_through;
        let area = first.area_at(first.position);
        let size = pet.config.size_px;
        let pos = (1..=MAX_PETS)
            .flat_map(|i| [i as f32, -(i as f32)])
            .map(|i| {
                pet.clamp(Point::new(
                    first.position.x + i * size * 0.93,
                    area.bottom(),
                ))
            })
            .rev()
            .max_by_key(|p| {
                self.pets
                    .iter()
                    .map(|other| other.position.distance_to(*p).min(size * 0.9) as i32)
                    .min()
            })
            .unwrap();
        pet.place_at(pos);
        pet.face(first.position.x);
        self.pets.push(pet);
        true
    }

    pub fn remove_at(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.pets.len() {
            return false;
        }
        let pet = self.pets.remove(index);
        if (pet.perch.is_some() || pet.requests.contains(&ShellRequest::UnwatchWindow))
            && self.pets.iter().all(|p| p.perch.is_none())
        {
            self.pending.push(ShellRequest::UnwatchWindow);
        }
        if pet.hold.is_some() || pet.press.is_some() {
            self.pending.push(ShellRequest::ClearStuckHold);
        }
        self.menu_pet = None;
        for pet in &mut self.pets {
            pet.turn.partner = None;
        }
        true
    }

    pub fn remove_last(&mut self) {
        if self.pets.len() > 1 {
            self.remove_at(self.pets.len() - 1);
        }
    }

    pub fn gather(&mut self, kind: Together) {
        self.together = Some(kind);
    }

    fn arrange(&mut self, kind: Together, at: Point, area: Rect) {
        let first = &self.pets[0];
        let size = first.config.size_px;
        let n = self.pets.len();
        let room = (area.width - size).max(0.);
        let gap = if kind == Together::FollowTrain {
            (size * 0.72).min(room / (n - 1) as f32)
        } else {
            row_gap(size, room, n, kind == Together::Sleep)
        };
        let width = gap * (n - 1) as f32;
        let left = area.left() + size.min(area.width) * 0.5;
        let start = left + (at.x - width * 0.5 - left).clamp(0., (room - width).max(0.));
        let point = |i: usize| Point::new(start + gap * i as f32, area.bottom());
        for (i, pet) in self.pets.iter_mut().enumerate() {
            let other = if kind == Together::FollowTrain {
                i.saturating_sub(1)
            } else if i % 2 == 0 && i + 1 < n {
                i + 1
            } else {
                i - 1
            };
            pet.turn.formation = Some((kind, point(i), point(other)));
        }
    }

    fn target(&self, at: Point) -> usize {
        self.pets
            .iter()
            .position(|p| p.hold.is_some() || p.press.is_some())
            .or_else(|| self.pets.iter().rposition(|p| p.bounds().contains(at)))
            .or_else(|| {
                self.pets
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        a.center()
                            .distance_to(at)
                            .total_cmp(&b.center().distance_to(at))
                    })
                    .map(|(i, _)| i)
            })
            .unwrap_or(0)
    }

    pub fn step(&mut self, input: &PetInput) -> GroupFrame {
        let mut focus = self.target(input.cursor);
        if input.shift_down
            && !input.primary_down
            && !self.pets[focus].bounds().contains(input.cursor)
            && self.pets[focus].hold.is_none()
            && self.pets[focus].press.is_none()
        {
            if let Some(owner) = self.pets.iter().position(|p| p.perch.is_some()) {
                focus = owner;
            }
        }
        if input.events.contains(&InputEvent::SecondaryDown) {
            self.menu_pet = Some(focus);
        }
        if input.events.contains(&InputEvent::PrimaryDown) {
            self.menu_pet = None;
        }
        if !input.commands.is_empty()
            && self.pets[focus].hold.is_none()
            && self.pets[focus].press.is_none()
        {
            focus = self.menu_pet.take().unwrap_or(focus);
        }
        let together = self.together.take();
        if self.pets.len() > 1 {
            let first = &self.pets[0];
            let displays = input.displays_changed.as_deref().unwrap_or(&first.displays);
            if input.summon {
                self.arrange(
                    Together::Sit,
                    input.cursor,
                    first.area_on(input.cursor, displays),
                );
            } else if let Some(kind) = together {
                let mut anchor = first.position;
                let area = first.area_on(anchor, displays);
                let mut count = 1;
                for pet in self.pets.iter().skip(1) {
                    if pet.area_on(pet.position, displays) == area {
                        count += 1;
                        anchor.x += (pet.position.x - anchor.x) / count as f32;
                    }
                }
                self.arrange(kind, anchor, area);
            }
        }
        if let Some(command) = self.pending_focus.take() {
            match command {
                FocusCommand::Start(duration_ms) => {
                    self.focus_timer.start(duration_ms, input.now_ms)
                }
                FocusCommand::Cancel => self.focus_timer.cancel(),
            }
        }
        if let Some(origin) = self.pending_toy.take() {
            if !self.pets[0].hidden {
                let first = &self.pets[0];
                let displays = input.displays_changed.as_deref().unwrap_or(&first.displays);
                let anchor = origin.unwrap_or_else(|| {
                    Point::new(
                        first.position.x,
                        first.position.y - first.config.size_px * 0.45,
                    )
                });
                let area = first.area_on(anchor, displays);
                let size = first.config.size_px;
                self.toy = Some(ToyState::spawn(
                    anchor,
                    area,
                    size,
                    input.now_ms,
                    &mut self.seeds,
                ));
                self.last_toy_ms = Some(input.now_ms);
            }
        }
        let mut toy_batted_species = None;
        if let Some(mut toy) = self.toy {
            if input.resumed_from_sleep || self.pets[0].hidden || input.now_ms >= toy.expires_at_ms
            {
                self.toy = None;
                self.last_toy_ms = None;
            } else {
                let dt = input
                    .now_ms
                    .saturating_sub(self.last_toy_ms.unwrap_or(input.now_ms));
                self.last_toy_ms = Some(input.now_ms);
                let displays = input
                    .displays_changed
                    .as_deref()
                    .unwrap_or(&self.pets[0].displays);
                let area = self.pets[0].area_on(toy.position, displays);
                toy.step(dt, area);
                if !toy.caught {
                    let target = Point::new(toy.position.x, area.bottom());
                    if let Some((idx, _)) = self
                        .pets
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| {
                            p.hold.is_none()
                                && p.press.is_none()
                                && !p.hidden
                                && p.current_priority() <= InterruptPriority::Lure
                        })
                        .min_by(|(_, a), (_, b)| {
                            a.position
                                .distance_to(target)
                                .total_cmp(&b.position.distance_to(target))
                        })
                    {
                        let size = self.pets[idx].config.size_px;
                        let close_x =
                            (self.pets[idx].position.x - toy.position.x).abs() <= size * 0.45;
                        let close_y = (area.bottom() - toy.position.y) <= size * 0.65;
                        if close_x && close_y {
                            toy.bat(self.pets[idx].position.x, input.now_ms);
                            toy_batted_species = Some(self.pets[idx].config.species);
                            self.pets[idx].tap_toy(toy.position.x);
                        } else if (self.pets[idx].position.x - target.x).abs() > size * 0.35
                            && self.pets[idx].motion.is_none()
                        {
                            self.pets[idx].chase_toy(target);
                        }
                    }
                }
                self.toy = Some(toy);
            }
        }
        let mut cache = None;
        let mut requests = std::mem::take(&mut self.pending);
        let mut pets = Vec::with_capacity(self.pets.len());
        for i in 0..self.pets.len() {
            let others = || {
                self.pets
                    .iter()
                    .enumerate()
                    .filter_map(|(j, p)| (j != i).then_some(p))
            };
            let wait = others().filter(|p| p.roaming()).count() >= 2;
            let mut destinations = [None; MAX_PETS - 1];
            for (slot, other) in destinations.iter_mut().zip(others()) {
                *slot = Some(
                    other
                        .queue
                        .iter()
                        .rev()
                        .find_map(|step| step.to)
                        .or_else(|| other.motion.map(|m| m.to))
                        .unwrap_or(other.position),
                );
            }
            let pet = &mut self.pets[i];
            pet.turn.destinations = destinations;
            if i != focus && !pet.turn.background {
                pet.guard.cancel_pointer();
                pet.lure.reset();
            }
            pet.turn.background = i != focus;
            pet.turn.wait = wait;
            pet.turn.window_busy = false;
            let mut frame = pet.step_shared(input, &mut cache);
            for request in frame.requests.drain(..) {
                if !requests.contains(&request) {
                    requests.push(request);
                }
            }
            pets.push(frame);
        }
        if self.pets.iter().any(|p| p.perch.is_some()) {
            requests.retain(|r| *r != ShellRequest::UnwatchWindow);
        }
        let paused_by_fullscreen = self.pets[0].fullscreen.is_fullscreen_active();
        let focus_completed =
            self.focus_timer
                .tick(input.now_ms, paused_by_fullscreen, input.resumed_from_sleep);
        if focus_completed && !self.pets[0].hidden && !paused_by_fullscreen {
            self.pets[0].celebrate_focus();
        }
        if self.pets[0].hidden {
            self.toy = None;
            self.last_toy_ms = None;
        }
        let poll = pets.iter().map(|f| f.cursor_poll_hz).max().unwrap();
        let wake = pets
            .iter()
            .filter_map(|f| f.next_wake_ms)
            .chain(self.focus_timer.next_wake_ms(input.now_ms))
            .chain(self.toy.map(|_| input.now_ms + FRAME_MS))
            .min();
        let mut chosen_sound = pets[focus].sound_cue.take();
        for frame in &mut pets {
            let cue = frame.sound_cue.take();
            if chosen_sound.is_none() {
                chosen_sound = cue;
            }
        }
        if focus_completed
            && !self.pets[0].hidden
            && !paused_by_fullscreen
            && self.config().sound_enabled
        {
            chosen_sound = Some(SoundCue::FocusDone);
        } else if let Some(species) = toy_batted_species {
            if chosen_sound.is_none() && self.config().sound_enabled && !self.pets[0].hidden {
                chosen_sound = Some(SoundCue::PawTap(species));
            }
        }
        if chosen_sound.is_none()
            && input.summon
            && pets[focus].visible
            && self.config().sound_enabled
        {
            chosen_sound = Some(SoundCue::Summon);
        }
        let sound_cue = chosen_sound.filter(|_| {
            let ready = self
                .last_sound_ms
                .is_none_or(|last| input.now_ms.saturating_sub(last) >= SOUND_COOLDOWN_MS);
            if ready {
                self.last_sound_ms = Some(input.now_ms);
            }
            ready
        });
        pets[focus].requests = requests;
        pets[focus].cursor_poll_hz = poll;
        pets[focus].next_wake_ms = wake;
        pets[focus].sound_cue = sound_cue;
        GroupFrame {
            pets,
            focus,
            focus_timer: self.focus_timer.status(),
            toy: self.toy,
        }
    }
}

impl PetEngine {
    pub(super) fn clearance(&self, point: Point) -> f32 {
        self.turn
            .destinations
            .iter()
            .flatten()
            .map(|p| (p.x - point.x).abs().max((p.y - point.y).abs()))
            .fold(f32::INFINITY, f32::min)
    }

    pub(super) fn room_at(&self, point: Point) -> bool {
        let distance = self.clearance(point);
        let size = self.config.size_px;
        if distance >= size * 0.75 {
            return true;
        }
        let area = self.area_at(point);
        let neighbors = self
            .turn
            .destinations
            .iter()
            .flatten()
            .filter(|p| {
                p.x >= area.left() && p.x <= area.right() && (p.y - point.y).abs() < size * 0.75
            })
            .count();
        let room = (area.width - size).max(0.);
        let spacing = room / neighbors.max(1) as f32;
        distance >= (spacing * 0.5).min(size * 0.75)
    }

    fn roaming(&self) -> bool {
        self.perch_wanted
            || self.priority == InterruptPriority::Autonomous
                && (self.motion.is_some()
                    || self.action.is_movement()
                    || self.queue.iter().any(|s| s.to.is_some()))
    }

    pub(super) fn join_group(&mut self, kind: Together, to: Point, other: Point) {
        if self.hold.is_some()
            || self.press.is_some()
            || self.current_priority() > InterruptPriority::Summon
        {
            return;
        }
        self.detach();
        let priority = InterruptPriority::Summon;
        let (act, ms) = match kind {
            Together::Sit => (ActionKind::Sit, 15_000),
            Together::Look => (ActionKind::LookAt, 8_000),
            Together::Sleep => (ActionKind::Sleep, 120_000),
            Together::FollowTrain => (ActionKind::Sit, 15_000),
        };
        let mut plan = Vec::new();
        if self.config.reduced_motion {
            self.position = to;
        } else if self.position.distance_to(to) > 1.0 {
            let gait = if kind == Together::FollowTrain {
                ActionKind::Walk
            } else {
                ActionKind::Run
            };
            plan.push(self.hurry(gait, priority, to, 300, 2_000));
        }
        plan.push(Step::still(act, priority, ms));
        self.force(plan);
        if kind != Together::Sit && (kind != Together::FollowTrain || to != other) {
            self.turn.partner = Some(Point::new(other.x, other.y - self.config.size_px * 0.56));
        }
    }

    pub(super) fn chase_toy(&mut self, to: Point) {
        if self.hold.is_some()
            || self.press.is_some()
            || self.current_priority() > InterruptPriority::Lure
        {
            return;
        }
        self.detach();
        let gait = if self.config.reduced_motion {
            ActionKind::Walk
        } else {
            ActionKind::Run
        };
        let step = self.hurry(gait, InterruptPriority::Lure, to, 180, 1_500);
        self.force(vec![
            step,
            Step::still(ActionKind::Sit, InterruptPriority::Lure, 400),
        ]);
    }

    pub(super) fn tap_toy(&mut self, toy_x: f32) {
        if self.hold.is_some() || self.press.is_some() {
            return;
        }
        self.face(toy_x);
        self.force(vec![
            Step::still(ActionKind::PawTap, InterruptPriority::Lure, 650),
            Step::still(ActionKind::Sit, InterruptPriority::Autonomous, 1_200),
        ]);
    }

    pub(super) fn celebrate_focus(&mut self) {
        if self.hold.is_some()
            || self.press.is_some()
            || self.current_priority() > InterruptPriority::Lure
        {
            return;
        }
        self.force(vec![
            Step::still(ActionKind::Stretch, InterruptPriority::Lure, 1_400),
            Step::still(ActionKind::Sit, InterruptPriority::Autonomous, 2_000),
        ]);
    }
}
