use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pet-platform-probe"))
        .args(args)
        .output()
        .unwrap()
}

fn json(args: &[&str]) -> Value {
    let output = run(args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn launch_config_emits_both_platform_descriptors() {
    let mac = json(&["launch-config", "--platform", "macos", "--json"]);
    assert_eq!(mac["valid"], true);
    assert_eq!(mac["file_name"], "com.desk2pet.app.agent.plist");
    let windows = json(&[
        "launch-config",
        "--platform",
        "windows",
        "--app-path",
        r"C:\Program Files\desk2pet\desk2pet.exe",
        "--bundle-id",
        "com.desk2pet.app",
        "--user-id",
        r"PC\user",
        "--json",
    ]);
    assert_eq!(windows["valid"], true);
    assert_eq!(windows["platform"], "windows");
}

#[test]
fn usage_errors_exit_with_code_two_and_show_an_example() {
    for args in [
        &["nope"][..],
        &["snapshot", "--bogus"],
        &["fullscreen-probe", "--iterations", "0"],
        &["fullscreen-probe", "--iterations"],
        &["launch-config", "--platform", "linux"],
        &[
            "launch-config",
            "--app-path",
            "relative.app",
            "--platform",
            "macos",
        ],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("pet-platform-probe "),
            "{args:?}"
        );
    }
}

#[test]
fn help_lists_every_subcommand() {
    let output = run(&["--help"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    for command in [
        "snapshot",
        "fullscreen-probe",
        "launch-config",
        "windows-m0-check",
    ] {
        assert!(text.contains(command), "{command}");
    }
}

#[cfg(not(target_os = "windows"))]
#[test]
fn windows_check_reports_unsupported_elsewhere() {
    let report = json(&["windows-m0-check", "--json"]);
    assert_eq!(report["status"], "platform_unsupported");
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn live_snapshot_is_consistent() {
    let report = json(&["snapshot", "--json"]);
    assert_eq!(report["status"], "ok");
    let displays = report["displays"].as_array().unwrap();
    assert!(!displays.is_empty());
    let raw = report["raw_window_count"].as_u64().unwrap();
    let filtered = report["filtered_window_count"].as_u64().unwrap();
    assert!(filtered <= raw);
    assert_eq!(report["windows"].as_array().unwrap().len() as u64, filtered);
    assert_eq!(
        report["surfaces"].as_array().unwrap().len() as u64,
        report["surface_count"].as_u64().unwrap()
    );
    assert!(report["surface_count"].as_u64().unwrap() > 0);
    assert!(report["elapsed_ms"].as_f64().unwrap() >= 0.0);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn live_fullscreen_probe_measures_requested_iterations() {
    let report = json(&["fullscreen-probe", "--iterations", "5", "--json"]);
    assert_eq!(report["status"], "ok");
    let benchmark = &report["benchmark"];
    assert_eq!(benchmark["iterations"], 5);
    assert_eq!(benchmark["missed_lookups"], 0);
    let median = benchmark["median_ms"].as_f64().unwrap();
    let p95 = benchmark["p95_ms"].as_f64().unwrap();
    let max = benchmark["max_ms"].as_f64().unwrap();
    assert!(median <= p95 && p95 <= max);
}
