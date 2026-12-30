mod launch_agent;
#[cfg(target_os = "macos")]
mod macos;
mod report;
#[cfg(target_os = "windows")]
mod windows_probe;

use std::process::ExitCode;

use serde_json::{json, Value};

const USAGE: &str = "\
pet-platform-probe <command> [options]

Commands:
  snapshot [--json]
      Capture windows and displays, then filter and clip perch surfaces.
  fullscreen-probe [--iterations N] [--json]
      Evaluate fullscreen state and time single-window lookups (default 50).
  launch-config [--platform macos|windows] [--app-path PATH] [--bundle-id ID] [--user-id ID] [--json]
      Generate and validate the crash-restart startup descriptor.
  windows-m0-check [--json]
      Run the Windows API capability checks.

Examples:
  pet-platform-probe snapshot --json
  pet-platform-probe launch-config --platform macos --app-path /Applications/desk2pet.app
";

const DEFAULT_ITERATIONS: usize = 50;
const MAX_ITERATIONS: usize = 10_000;
const DEFAULT_BUNDLE_ID: &str = "com.desk2pet.app";

struct Options(Vec<(String, String)>);

impl Options {
    fn parse(args: &[String], valued: &[&str]) -> Result<Self, String> {
        let mut options = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let value = if arg == "--json" {
                String::new()
            } else if valued.contains(&arg.as_str()) {
                args.next()
                    .ok_or_else(|| format!("{arg} needs a value"))?
                    .clone()
            } else {
                return Err(format!("unknown option {arg:?}"));
            };
            options.push((arg.clone(), value));
        }
        Ok(Self(options))
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

enum Failure {
    Usage(String),
    Runtime(String),
}

fn launch_config(options: &Options) -> Result<Value, Failure> {
    let host = if cfg!(target_os = "windows") {
        "windows"
    } else {
        "macos"
    };
    let bundle_id = options.get("--bundle-id").unwrap_or(DEFAULT_BUNDLE_ID);
    let app_path = options.get("--app-path");
    let (descriptor, validation) = match options.get("--platform").unwrap_or(host) {
        "macos" => {
            let path = app_path.unwrap_or("/Applications/desk2pet.app");
            let descriptor =
                launch_agent::macos_launch_agent(bundle_id, path).map_err(Failure::Usage)?;
            let validation = launch_agent::validate_launch_agent_plist(&descriptor.content);
            (descriptor, validation)
        }
        "windows" => {
            let path = app_path.unwrap_or(r"C:\Program Files\desk2pet\desk2pet.exe");
            let user_id = options.get("--user-id").map(str::to_string).or_else(|| {
                if !cfg!(target_os = "windows") {
                    return None;
                }
                let domain = std::env::var("USERDOMAIN").ok()?;
                let name = std::env::var("USERNAME").ok()?;
                Some(format!("{domain}\\{name}"))
            });
            let descriptor =
                launch_agent::windows_startup_task(bundle_id, path, user_id.as_deref())
                    .map_err(Failure::Usage)?;
            let validation = launch_agent::validate_windows_task_xml(&descriptor.content);
            (descriptor, validation)
        }
        other => return Err(Failure::Usage(format!("unknown platform {other:?}"))),
    };
    validation.map_err(|problems| Failure::Runtime(problems.join("; ")))?;
    let mut value =
        serde_json::to_value(descriptor).map_err(|e| Failure::Runtime(e.to_string()))?;
    value["command"] = json!("launch-config");
    value["status"] = json!("ok");
    value["valid"] = json!(true);
    Ok(value)
}

fn iterations(options: &Options) -> Result<usize, Failure> {
    let Some(text) = options.get("--iterations") else {
        return Ok(DEFAULT_ITERATIONS);
    };
    text.parse()
        .ok()
        .filter(|n| (1..=MAX_ITERATIONS).contains(n))
        .ok_or_else(|| {
            Failure::Usage(format!(
                "--iterations must be 1..={MAX_ITERATIONS}, e.g. pet-platform-probe fullscreen-probe --iterations 50"
            ))
        })
}

fn run(args: &[String]) -> Result<(Value, bool), Failure> {
    let (command, rest) = args
        .split_first()
        .ok_or_else(|| Failure::Usage("missing command".to_string()))?;
    let valued: &[&str] = match command.as_str() {
        "snapshot" | "windows-m0-check" => &[],
        "fullscreen-probe" => &["--iterations"],
        "launch-config" => &["--platform", "--app-path", "--bundle-id", "--user-id"],
        other => return Err(Failure::Usage(format!("unknown command {other:?}"))),
    };
    let options = Options::parse(rest, valued).map_err(Failure::Usage)?;
    let value = match command.as_str() {
        "snapshot" => report::snapshot().map_err(Failure::Runtime)?,
        "fullscreen-probe" => {
            report::fullscreen_probe(iterations(&options)?).map_err(Failure::Runtime)?
        }
        "launch-config" => launch_config(&options)?,
        _ => report::windows_m0_check().map_err(Failure::Runtime)?,
    };
    Ok((value, options.get("--json").is_some()))
}

fn print_text(value: &Value, indent: usize) {
    let pad = " ".repeat(indent);
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                match item {
                    Value::Object(_) => {
                        println!("{pad}{key}:");
                        print_text(item, indent + 2);
                    }
                    Value::Array(items) => {
                        println!("{pad}{key}: {} item(s)", items.len());
                        for entry in items {
                            println!("{pad}  - {entry}");
                        }
                    }
                    Value::String(text) if text.contains('\n') => {
                        println!("{pad}{key}:\n{text}");
                    }
                    Value::String(text) => println!("{pad}{key}: {text}"),
                    other => println!("{pad}{key}: {other}"),
                }
            }
        }
        other => println!("{pad}{other}"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok((value, true)) => {
            println!("{value:#}");
            ExitCode::SUCCESS
        }
        Ok((value, false)) => {
            print_text(&value, 0);
            ExitCode::SUCCESS
        }
        Err(Failure::Usage(message)) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}
