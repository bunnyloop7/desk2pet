use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct LaunchDescriptor {
    pub platform: &'static str,
    pub registration: &'static str,
    pub file_name: String,
    pub relative_path: Option<String>,
    pub file_encoding: &'static str,
    pub content: String,
    pub warnings: Vec<String>,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn check_bundle_id(bundle_id: &str) -> Result<(), String> {
    let segments: Vec<&str> = bundle_id.split('.').collect();
    let valid = segments.len() >= 2
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    valid
        .then_some(())
        .ok_or_else(|| format!("invalid bundle id {bundle_id:?}, expected e.g. com.desk2pet.app"))
}

fn mac_executable(app_path: &str) -> Result<&str, String> {
    app_path
        .strip_suffix(".app")
        .filter(|_| app_path.starts_with('/') && !app_path.chars().any(char::is_control))
        .and_then(|path| path.rsplit('/').next())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            format!("invalid app path {app_path:?}, expected e.g. /Applications/desk2pet.app")
        })
}

fn check_windows_path(app_path: &str) -> Result<(), String> {
    let mut chars = app_path.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.next() == Some(':')
        && chars.next() == Some('\\');
    let valid = drive
        && app_path.to_ascii_lowercase().ends_with(".exe")
        && !app_path
            .chars()
            .any(|c| c.is_control() || "\"<>|?*".contains(c));
    valid.then_some(()).ok_or_else(|| {
        format!(
            r"invalid app path {app_path:?}, expected e.g. C:\Program Files\desk2pet\desk2pet.exe"
        )
    })
}

pub fn macos_launch_agent(bundle_id: &str, app_path: &str) -> Result<LaunchDescriptor, String> {
    check_bundle_id(bundle_id)?;
    let executable = escape(mac_executable(app_path)?);
    let label = format!("{bundle_id}.agent");
    let file_name = format!("{label}.plist");
    let content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>BundleProgram</key>
  <string>Contents/MacOS/{executable}</string>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>ThrottleInterval</key>
  <integer>10</integer>
</dict>
</plist>
"#
    );
    Ok(LaunchDescriptor {
        platform: "macos",
        registration: "SMAppService.agent(plistName:)",
        relative_path: Some(format!("Contents/Library/LaunchAgents/{file_name}")),
        file_name,
        file_encoding: "utf-8",
        content,
        warnings: Vec::new(),
    })
}

pub fn windows_startup_task(
    bundle_id: &str,
    app_path: &str,
    user_id: Option<&str>,
) -> Result<LaunchDescriptor, String> {
    check_bundle_id(bundle_id)?;
    check_windows_path(app_path)?;
    let user = user_id
        .map(|id| format!("\n      <UserId>{}</UserId>", escape(id)))
        .unwrap_or_default();
    let warnings = match user_id {
        Some(_) => Vec::new(),
        None => vec![
            "no user id: registering a logon trigger for all users needs admin rights; pass --user-id DOMAIN\\name"
                .to_string(),
        ],
    };
    let command = escape(app_path);
    let content = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <URI>\{bundle_id}</URI>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>{user}
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
    </Exec>
  </Actions>
</Task>
"#
    );
    Ok(LaunchDescriptor {
        platform: "windows",
        registration: "Task Scheduler per-user logon task",
        file_name: format!("{bundle_id}.task.xml"),
        relative_path: None,
        file_encoding: "utf-16le-bom",
        content,
        warnings,
    })
}

fn well_formed(xml: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    let mut roots = 0;
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        let Some(length) = rest[start..].find('>') else {
            return false;
        };
        let tag = &rest[start + 1..start + length];
        rest = &rest[start + length + 1..];
        if tag.starts_with('?') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if open.pop() != Some(name) {
                return false;
            }
            continue;
        }
        if open.is_empty() {
            roots += 1;
        }
        if !tag.ends_with('/') {
            open.push(tag.split_whitespace().next().unwrap_or_default());
        }
    }
    roots == 1 && open.is_empty()
}

fn validate(xml: &str, required: &[(&str, &str)]) -> Result<(), Vec<String>> {
    let body: String = xml.lines().map(str::trim).collect();
    let mut problems = Vec::new();
    if !well_formed(xml) {
        problems.push("document is not well-formed XML".to_string());
    }
    problems.extend(
        required
            .iter()
            .filter(|(_, fragment)| !body.contains(fragment))
            .map(|(name, _)| format!("missing or wrong {name}")),
    );
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

pub fn validate_launch_agent_plist(xml: &str) -> Result<(), Vec<String>> {
    validate(
        xml,
        &[
            ("Label", "<key>Label</key><string>"),
            (
                "BundleProgram",
                "<key>BundleProgram</key><string>Contents/MacOS/",
            ),
            (
                "KeepAlive",
                "<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>",
            ),
            (
                "ProcessType",
                "<key>ProcessType</key><string>Interactive</string>",
            ),
            (
                "ThrottleInterval",
                "<key>ThrottleInterval</key><integer>10</integer>",
            ),
        ],
    )
}

pub fn validate_windows_task_xml(xml: &str) -> Result<(), Vec<String>> {
    validate(
        xml,
        &[
            ("LogonTrigger", "<LogonTrigger>"),
            ("LogonType", "<LogonType>InteractiveToken</LogonType>"),
            ("RunLevel", "<RunLevel>LeastPrivilege</RunLevel>"),
            (
                "MultipleInstancesPolicy",
                "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            ),
            (
                "ExecutionTimeLimit",
                "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            ),
            (
                "RestartOnFailure",
                "<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>",
            ),
            ("Command", "<Command>"),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "com.desk2pet.app";
    const MAC_APP: &str = "/Applications/desk2pet.app";
    const WIN_APP: &str = r"C:\Program Files\desk2pet\desk2pet.exe";

    fn compact(xml: &str) -> String {
        xml.lines().map(str::trim).collect()
    }

    #[test]
    fn plist_restarts_only_after_a_crash() {
        let agent = macos_launch_agent(ID, MAC_APP).unwrap();
        assert_eq!(agent.file_name, "com.desk2pet.app.agent.plist");
        assert_eq!(
            agent.relative_path.as_deref(),
            Some("Contents/Library/LaunchAgents/com.desk2pet.app.agent.plist")
        );
        assert_eq!(agent.registration, "SMAppService.agent(plistName:)");
        let body = compact(&agent.content);
        for expected in [
            "<key>Label</key><string>com.desk2pet.app.agent</string>",
            "<key>BundleProgram</key><string>Contents/MacOS/desk2pet</string>",
            "<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>",
            "<key>ProcessType</key><string>Interactive</string>",
            "<key>ThrottleInterval</key><integer>10</integer>",
        ] {
            assert!(body.contains(expected), "{expected}");
        }
        assert_eq!(validate_launch_agent_plist(&agent.content), Ok(()));
    }

    #[test]
    fn plist_escapes_markup_in_the_executable_name() {
        let agent = macos_launch_agent(ID, "/Applications/a&b<c>.app").unwrap();
        assert!(agent.content.contains("Contents/MacOS/a&amp;b&lt;c&gt;"));
        assert_eq!(validate_launch_agent_plist(&agent.content), Ok(()));
    }

    #[test]
    fn plist_validator_reports_broken_documents() {
        let good = macos_launch_agent(ID, MAC_APP).unwrap().content;
        assert!(validate_launch_agent_plist(&good.replace("<false/>", "<true/>")).is_err());
        assert!(validate_launch_agent_plist(&good.replace("</plist>", "")).is_err());
        assert!(validate_launch_agent_plist("").is_err());
    }

    #[test]
    fn task_runs_at_logon_without_elevation_and_restarts_on_failure() {
        let task = windows_startup_task(ID, WIN_APP, Some(r"PC\user")).unwrap();
        let body = compact(&task.content);
        for expected in [
            "<LogonTrigger><Enabled>true</Enabled><UserId>PC\\user</UserId></LogonTrigger>",
            "<LogonType>InteractiveToken</LogonType>",
            "<RunLevel>LeastPrivilege</RunLevel>",
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>",
            "<Command>C:\\Program Files\\desk2pet\\desk2pet.exe</Command>",
        ] {
            assert!(body.contains(expected), "{expected}");
        }
        assert_eq!(task.file_encoding, "utf-16le-bom");
        assert_eq!(validate_windows_task_xml(&task.content), Ok(()));
    }

    #[test]
    fn task_without_a_user_warns_about_admin_rights() {
        let task = windows_startup_task(ID, WIN_APP, None).unwrap();
        assert!(!task.content.contains("<UserId>"));
        assert!(task.warnings.iter().any(|w| w.contains("--user-id")));
    }

    #[test]
    fn task_validator_rejects_elevation() {
        let good = windows_startup_task(ID, WIN_APP, None).unwrap().content;
        let elevated = good.replace("LeastPrivilege", "HighestAvailable");
        assert!(validate_windows_task_xml(&elevated).is_err());
    }

    #[test]
    fn invalid_identifiers_and_paths_are_rejected() {
        for id in ["", "desk2pet", "com..app", "com.desk2pet/app", "com.a b"] {
            assert!(macos_launch_agent(id, MAC_APP).is_err(), "{id}");
            assert!(windows_startup_task(id, WIN_APP, None).is_err(), "{id}");
        }
        for path in [
            "desk2pet.app",
            "/Applications/desk2pet",
            "/a\nb.app",
            "/.app",
        ] {
            assert!(macos_launch_agent(ID, path).is_err(), "{path}");
        }
        for path in [
            "desk2pet.exe",
            r"C:\desk2pet",
            "/usr/bin/x.exe",
            "C:\\a\nb.exe",
        ] {
            assert!(windows_startup_task(ID, path, None).is_err(), "{path}");
        }
    }
}
