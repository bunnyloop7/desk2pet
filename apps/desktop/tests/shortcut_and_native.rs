mod common;

use std::time::Duration;

use common::{mock, Rig, TempDir};
use pet_core::{logical_frames, PhysicalDisplay, PlatformConvention, Point, Rect};
use pet_desktop::native::{
    hit_rect, logical_to_physical, picture_rect, premultiply, raster_side, wait_timeout,
    RenderGate, GROUND_OFFSET,
};
use pet_desktop::shortcut::{parse_shortcut, Key, Modifiers, Shortcut};
use pet_desktop::store::AppSettings;

#[test]
fn shortcuts_map_to_the_key_codes_of_both_systems() {
    let summon = parse_shortcut("Ctrl+Option+P").unwrap();
    assert_eq!(
        summon,
        Shortcut {
            modifiers: Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::default()
            },
            key: Key::Letter(b'P'),
        }
    );
    assert_eq!(
        (summon.mac_key_code(), summon.carbon_modifiers()),
        (35, 0x1800)
    );
    let hide = parse_shortcut("Ctrl+Alt+H").unwrap();
    assert_eq!(
        (hide.windows_key_code(), hide.windows_modifiers()),
        (0x48, 0x3)
    );
    let function = parse_shortcut(" control + shift + F12 ").unwrap();
    assert_eq!(function.key, Key::Function(12));
    assert_eq!(
        (function.mac_key_code(), function.windows_key_code()),
        (111, 0x7B)
    );
    let space = parse_shortcut("Cmd+Space").unwrap();
    assert_eq!(
        (space.carbon_modifiers(), space.windows_modifiers()),
        (0x100, 0x8)
    );
    let digit = parse_shortcut("Win+0").unwrap();
    assert_eq!((digit.mac_key_code(), digit.windows_key_code()), (29, 0x30));
}

#[test]
fn unusable_shortcuts_are_rejected() {
    for text in [
        "",
        "P",
        "Shift+P",
        "Ctrl+",
        "Ctrl",
        "Ctrl+Ctrl+P",
        "Ctrl+Control+P",
        "Ctrl+Hyper+P",
        "Ctrl+F13",
        "Ctrl+F01",
        "Ctrl+PP",
        "P+Ctrl",
    ] {
        assert_eq!(parse_shortcut(text), None, "{text:?}");
    }
}

#[test]
fn default_shortcuts_are_registrable_on_both_systems() {
    for platform in [PlatformConvention::MacOs, PlatformConvention::Windows] {
        let settings = AppSettings::for_platform(platform);
        for text in [settings.summon_shortcut, settings.hide_shortcut] {
            let text = text.unwrap();
            assert!(parse_shortcut(&text).is_some(), "{text}");
        }
    }
}

#[test]
fn overlay_rectangles_stand_on_the_pet_position() {
    let position = Point::new(500.0, 900.0);
    assert_eq!(
        hit_rect(position, 100.0),
        Rect::new(450.0, 800.0, 100.0, 100.0)
    );
    let picture = picture_rect(position, 100.0);
    assert!((picture.bottom() - 900.0 - 100.0 * GROUND_OFFSET).abs() < 0.001);
    assert_eq!((picture.x, picture.width), (450.0, 100.0));
    assert_eq!(raster_side(128.0, 1.5), 192);
    assert_eq!(raster_side(0.0, 2.0), 1);
}

#[test]
fn pixels_are_premultiplied_in_either_channel_order() {
    let pixel = [255, 128, 0, 128];
    assert_eq!(premultiply(&pixel, false), [128, 64, 0, 128]);
    assert_eq!(premultiply(&pixel, true), [0, 64, 128, 128]);
}

#[test]
fn logical_points_map_onto_mixed_scale_displays() {
    let physical = [
        PhysicalDisplay {
            frame: Rect::new(0.0, 0.0, 3000.0, 2000.0),
            scale_factor: 2.0,
            is_primary: true,
        },
        PhysicalDisplay {
            frame: Rect::new(3000.0, 0.0, 1920.0, 1080.0),
            scale_factor: 1.0,
            is_primary: false,
        },
    ];
    let logical = logical_frames(&physical);
    let map = |x, y| logical_to_physical(Point::new(x, y), &physical, &logical);
    assert_eq!(map(100.0, 50.0), Point::new(200.0, 100.0));
    assert_eq!(map(1600.0, 50.0), Point::new(3100.0, 50.0));
    assert_eq!(map(1500.0, 50.0), Point::new(3000.0, 50.0));
}

#[test]
fn the_loop_sleeps_until_the_earliest_deadline() {
    let millis = Duration::from_millis;
    assert_eq!(wait_timeout(1_000, None, 0, None, None), None);
    assert_eq!(
        wait_timeout(1_000, Some(1_500), 10, None, None),
        Some(millis(100))
    );
    assert_eq!(
        wait_timeout(1_000, Some(1_040), 10, Some(millis(70)), None),
        Some(millis(40))
    );
    assert_eq!(
        wait_timeout(1_000, None, 0, Some(millis(70)), Some(millis(20))),
        Some(millis(20))
    );
    assert_eq!(
        wait_timeout(1_000, Some(900), 0, None, None),
        Some(millis(1))
    );
}

#[test]
fn an_unchanged_picture_is_not_drawn_again() {
    let dir = TempDir::new("gate");
    let mut rig = Rig::start(&dir, mock(PlatformConvention::MacOs));
    rig.tick(16);
    let backend = rig.host.backend();
    let output = backend.last_output.as_ref().unwrap();
    let frame = backend.last_frame.as_ref().unwrap();
    let mut gate = RenderGate::default();
    assert!(gate.admit(output, frame, 256));
    assert!(!gate.admit(output, frame, 256));
    assert!(gate.admit(output, frame, 512));
    gate.reset();
    assert!(gate.admit(output, frame, 512));
}
