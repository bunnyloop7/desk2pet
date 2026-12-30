#![allow(dead_code)]

use pet_core::{DisplayInfo, Rect, WindowSnapshot};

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
    }
}
