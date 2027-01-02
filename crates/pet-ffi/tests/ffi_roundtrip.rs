use std::ptr::{null, null_mut};

use pet_ffi::*;
use serde_json::{json, Value};

const DISPLAYS: &str = r#"[{"display_id":"main","frame":{"x":0,"y":0,"width":1500,"height":1000},"work_area":{"x":0,"y":30,"width":1500,"height":920},"dock_rect":null,"scale_factor":2.0,"refresh_hz":60.0,"is_primary":true,"notch_inset_top":0.0}]"#;

fn create(seed: u64, config: &str, displays: &str) -> *mut D2pHandle {
    unsafe {
        d2p_engine_new(
            seed,
            config.as_ptr(),
            config.len(),
            displays.as_ptr(),
            displays.len(),
        )
    }
}

fn call(handle: *mut D2pHandle, input: &[u8]) -> Value {
    unsafe {
        let buffer = d2p_alloc(input.len());
        std::ptr::copy_nonoverlapping(input.as_ptr(), buffer, input.len());
        let mut len = 0;
        let out = d2p_engine_step_and_render_json(handle, buffer, input.len(), &mut len);
        d2p_dealloc(buffer, input.len());
        assert!(!out.is_null());
        let value = serde_json::from_slice(std::slice::from_raw_parts(out, len)).expect("json");
        d2p_buffer_free(out, len);
        value
    }
}

fn run(handle: *mut D2pHandle) -> Vec<Value> {
    (0..30u64)
        .map(|i| {
            let input = json!({"now_ms": 1000 + i * 400, "cursor": {"x": 20.0, "y": 60.0}});
            call(handle, input.to_string().as_bytes())
        })
        .collect()
}

fn update(handle: *mut D2pHandle, config: &str) -> i32 {
    unsafe { d2p_engine_update_config_json(handle, config.as_ptr(), config.len()) }
}

#[test]
fn full_lifecycle_over_the_c_abi() {
    assert_eq!(d2p_abi_version(), 1);
    let handle = create(7, "", DISPLAYS);
    assert!(!handle.is_null());
    let first = run(handle);
    for value in &first {
        assert_eq!(value["step"]["visible"], true);
        assert_eq!(value["frame"]["size_px"], 240.0);
        assert!(value["frame"]["parts"].as_array().unwrap().len() >= 14);
    }

    let position = first[29]["step"]["position"].clone();
    assert_eq!(update(handle, r#"{"size_px":320}"#), 0);
    let resized = call(handle, br#"{"now_ms":13000}"#);
    assert_eq!(resized["frame"]["size_px"], 320.0);
    let moved =
        resized["step"]["position"]["x"].as_f64().unwrap() - position["x"].as_f64().unwrap();
    assert!(moved.abs() < 100.0, "state was reset: {moved}");
    assert_ne!(update(handle, "{broken"), 0);
    assert_ne!(update(handle, r#"{"size_px":-1}"#), 0);
    assert_eq!(
        call(handle, br#"{"now_ms":13016}"#)["frame"]["size_px"],
        320.0
    );

    assert_eq!(update(handle, "{}"), 0);
    assert_eq!(unsafe { d2p_engine_reset(handle, 7) }, 0);
    assert_eq!(run(handle), first);
    let other = create(7, "{}", DISPLAYS);
    assert_eq!(run(other), first);

    for bad in [&b"{nope"[..], b"[]1", b"\xff\xfe", b""] {
        assert!(call(handle, bad)["error"].is_string());
    }
    let hidden = call(handle, br#"{"now_ms":20000,"fullscreen":{"native":true}}"#);
    assert_eq!(hidden["step"]["visible"], false);

    unsafe {
        d2p_engine_free(handle);
        d2p_engine_free(other);
    }
}

#[test]
fn invalid_arguments_are_rejected_without_panic() {
    assert!(create(1, "{broken", DISPLAYS).is_null());
    assert!(create(1, "", "not json").is_null());
    assert!(create(1, r#"{"size_px":0}"#, DISPLAYS).is_null());
    unsafe {
        let mut len = 0;
        let out = d2p_engine_step_and_render_json(null_mut(), null(), 0, &mut len);
        let value: Value =
            serde_json::from_slice(std::slice::from_raw_parts(out, len)).expect("json");
        assert!(value["error"].is_string());
        d2p_buffer_free(out, len);
        assert!(d2p_engine_step_and_render_json(null_mut(), null(), 0, null_mut()).is_null());
        assert_ne!(d2p_engine_reset(null_mut(), 1), 0);
        assert_ne!(d2p_engine_update_config_json(null_mut(), null(), 0), 0);
        d2p_engine_free(null_mut());
        d2p_dealloc(d2p_alloc(0), 0);
    }
}

#[test]
fn header_declares_every_export() {
    let header = include_str!("../include/desk2pet.h");
    let source = include_str!("../src/lib.rs");
    let exports: Vec<_> = source
        .split("extern \"C\" fn ")
        .skip(1)
        .map(|rest| rest.split('(').next().unwrap())
        .collect();
    assert_eq!(exports.len(), 10);
    for name in exports {
        assert!(header.contains(&format!("{name}(")), "{name}");
    }
}
