#![allow(dead_code)]

use pet_core::{
    hit_test_grab_zone, DisplayInfo, GrabZone, InputEvent, PetConfig, PetEngine, PetInput, Point,
    Rect, StepOutput, WindowSnapshot,
};

pub fn display(id: &str, frame: Rect, work_area: Rect) -> DisplayInfo {
    DisplayInfo {
        display_id: id.to_string(),
        frame,
        work_area,
        dock_rect: None,
        scale_factor: 2.0,
        refresh_hz: 60.0,
        is_primary: id == "main",
        notch_inset_top: 0.0,
    }
}

pub fn main_display() -> DisplayInfo {
    display(
        "main",
        Rect::new(0.0, 0.0, 1500.0, 1000.0),
        Rect::new(0.0, 30.0, 1500.0, 920.0),
    )
}

pub fn window(id: u64, z_order: usize, bounds: Rect) -> WindowSnapshot {
    WindowSnapshot {
        id,
        owner_name: format!("App{id}"),
        bounds,
        z_order,
        is_visible: true,
        is_minimized: false,
        is_maximized: false,
        is_transparent: false,
        alpha: 1.0,
        is_click_through: false,
        is_on_current_desktop: true,
        is_self: false,
        is_regular_app: true,
        is_cloaked: false,
        is_box: false,
        parent_window_id: None,
    }
}

pub struct Sim {
    pub engine: PetEngine,
    pub input: PetInput,
    pub out: StepOutput,
    pub size: f32,
}

impl Sim {
    pub fn new(seed: u64, config: PetConfig) -> Self {
        let size = config.size_px;
        let mut engine = PetEngine::new(seed, config, vec![main_display()]);
        let input = PetInput {
            now_ms: 1_000,
            local_hour: 12,
            cursor: Point::new(20.0, 60.0),
            ..PetInput::default()
        };
        let out = engine.step(&input);
        Self {
            engine,
            input,
            out,
            size,
        }
    }

    pub fn tick(&mut self, ms: u64) -> &StepOutput {
        self.input.now_ms += ms;
        self.out = self.engine.step(&self.input);
        self.input.events.clear();
        self.input.commands.clear();
        self.input.window_events.clear();
        self.input.targeted_window_events.clear();
        self.input.windows = None;
        self.input.fullscreen = None;
        self.input.displays_changed = None;
        self.input.summon = false;
        self.input.hide = false;
        self.input.input_lost = false;
        self.input.resumed_from_sleep = false;
        &self.out
    }

    pub fn run(&mut self, total_ms: u64) {
        for _ in 0..total_ms / 16 {
            self.tick(16);
        }
    }

    pub fn center(&self) -> Point {
        Point::new(self.out.position.x, self.out.position.y - self.size / 2.0)
    }

    pub fn zone_point(&self, zone: GrabZone) -> Point {
        let profile = self.engine.config().species.body_profile(self.size);
        let origin = Point::new(
            self.out.position.x - self.size / 2.0,
            self.out.position.y - self.size,
        );
        let mut hits = Vec::new();
        for step_y in 0..48 {
            for step_x in 0..48 {
                let local = Point::new(
                    (step_x as f32 + 0.5) * self.size / 48.0,
                    (step_y as f32 + 0.5) * self.size / 48.0,
                );
                if hit_test_grab_zone(local, self.size, self.out.facing, &profile) == zone {
                    hits.push(local);
                }
            }
        }
        assert!(!hits.is_empty(), "zone {zone:?} not reachable");
        let count = hits.len() as f32;
        let middle = Point::new(
            hits.iter().map(|p| p.x).sum::<f32>() / count,
            hits.iter().map(|p| p.y).sum::<f32>() / count,
        );
        let local = if hit_test_grab_zone(middle, self.size, self.out.facing, &profile) == zone {
            middle
        } else {
            hits[0]
        };
        Point::new(origin.x + local.x, origin.y + local.y)
    }

    pub fn press(&mut self, at: Point) {
        self.input.cursor = at;
        self.input.shift_down = true;
        self.tick(16);
        self.input.primary_down = true;
        self.input.events.push(InputEvent::PrimaryDown);
        self.tick(16);
    }

    pub fn grab(&mut self, zone: GrabZone) {
        let at = self.zone_point(zone);
        self.press(at);
        self.input.cursor = Point::new(at.x + 10.0, at.y - 2.0);
        self.tick(16);
    }

    pub fn release(&mut self) {
        self.input.primary_down = false;
        self.input.shift_down = false;
        self.input.events.push(InputEvent::PrimaryUp);
        self.tick(16);
    }
}
