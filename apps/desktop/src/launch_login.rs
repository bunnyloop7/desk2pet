use std::path::{Path, PathBuf};

pub const MACOS_LOGIN_LABEL: &str = "com.desk2pet.app.login";
pub const WINDOWS_RUN_VALUE: &str = "desk2pet";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchAtLoginState {
    #[default]
    Disabled,
    Enabled,
    DisabledBySystem,
    UnsupportedDevBuild,
}

impl LaunchAtLoginState {
    pub fn is_enabled(self) -> bool {
        self == Self::Enabled
    }
}

fn is_dev_target_path(path: &Path) -> bool {
    path.to_string_lossy()
        .split(['/', '\\'])
        .any(|segment| segment.eq_ignore_ascii_case("target"))
}

pub fn installed_macos_executable(exe: &Path) -> Option<PathBuf> {
    if is_dev_target_path(exe) || !exe.is_absolute() {
        return None;
    }
    let raw = exe.to_string_lossy();
    if raw.contains("/AppTranslocation/") || raw.starts_with("/Volumes/") {
        return None;
    }
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle_dir = contents_dir.parent()?;
    let bundle_name = bundle_dir.file_name()?.to_str()?;
    bundle_name.ends_with(".app").then(|| exe.to_path_buf())
}

pub fn installed_windows_executable(exe: &Path) -> Option<PathBuf> {
    if is_dev_target_path(exe) {
        return None;
    }
    let text = exe.to_str()?;
    let mut chars = text.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.next() == Some(':')
        && chars.next() == Some('\\');
    if !drive || !text.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    if text
        .chars()
        .any(|c| c.is_control() || "\"<>|?*".contains(c))
    {
        return None;
    }
    Some(exe.to_path_buf())
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn macos_login_plist(label: &str, executable: &Path) -> String {
    let program = escape_xml(&executable.to_string_lossy());
    let label = escape_xml(label);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>--autostart</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

pub fn windows_run_command(executable: &Path) -> String {
    format!("\"{}\" --autostart", executable.display())
}

pub fn parse_windows_startup_approved(bytes: &[u8]) -> bool {
    match bytes.first().copied() {
        None => true,
        Some(flag) => flag & 1 == 0 && flag != 0,
    }
}

pub fn macos_plist_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{MACOS_LOGIN_LABEL}.plist"))
}

fn parse_plist_program(plist: &str) -> Option<String> {
    let after = plist.split("<key>ProgramArguments</key>").nth(1)?;
    let start = after.find("<string>")? + "<string>".len();
    let rest = &after[start..];
    let end = rest.find("</string>")?;
    Some(
        rest[..end]
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">"),
    )
}

pub fn query_macos_plist(home: &Path, exe: &Path) -> LaunchAtLoginState {
    let path = macos_plist_path(home);
    if let Ok(content) = std::fs::read_to_string(&path) {
        let valid_target = parse_plist_program(&content)
            .map(PathBuf::from)
            .is_some_and(|registered| {
                installed_macos_executable(&registered).is_some()
                    && (registered == exe || registered.is_file())
            });
        if valid_target {
            return LaunchAtLoginState::Enabled;
        }
    }
    if installed_macos_executable(exe).is_none() {
        LaunchAtLoginState::UnsupportedDevBuild
    } else {
        LaunchAtLoginState::Disabled
    }
}

pub fn apply_macos_plist(home: &Path, exe: &Path, enabled: bool) -> Result<bool, String> {
    let path = macos_plist_path(home);
    if !enabled {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(false),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err.to_string()),
        }
    }
    let Some(installed) = installed_macos_executable(exe) else {
        return Err("development binary cannot be registered for login start".to_string());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let plist = macos_login_plist(MACOS_LOGIN_LABEL, &installed);
    let temp = path.with_extension("plist.tmp");
    crate::fsio::write_synced(&temp, plist.as_bytes()).map_err(|e| e.to_string())?;
    crate::fsio::replace(&temp, &path).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(target_os = "macos")]
pub fn query_system_state() -> LaunchAtLoginState {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return LaunchAtLoginState::Disabled;
    };
    let Ok(exe) = std::env::current_exe() else {
        return LaunchAtLoginState::UnsupportedDevBuild;
    };
    query_macos_plist(&home, &exe)
}

#[cfg(target_os = "macos")]
pub fn set_system_state(enabled: bool) -> Result<bool, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    apply_macos_plist(&home, &exe, enabled)
}

#[cfg(target_os = "windows")]
mod windows_reg {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_SZ,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const APPROVED_KEY: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn has_run_entry() -> bool {
        let mut key: HKEY = null_mut();
        let subkey = wide(RUN_KEY);
        let value = wide(WINDOWS_RUN_VALUE);
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return false;
            }
            let mut kind = 0u32;
            let mut len = 0u32;
            let status =
                RegQueryValueExW(key, value.as_ptr(), null(), &mut kind, null_mut(), &mut len);
            RegCloseKey(key);
            status == ERROR_SUCCESS && len > 0
        }
    }

    fn is_startup_approved() -> bool {
        let mut key: HKEY = null_mut();
        let subkey = wide(APPROVED_KEY);
        let value = wide(WINDOWS_RUN_VALUE);
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return true;
            }
            let mut kind = 0u32;
            let mut buf = [0u8; 32];
            let mut len = buf.len() as u32;
            let status = RegQueryValueExW(
                key,
                value.as_ptr(),
                null(),
                &mut kind,
                buf.as_mut_ptr(),
                &mut len,
            );
            RegCloseKey(key);
            if status != ERROR_SUCCESS || kind != REG_BINARY {
                return true;
            }
            parse_windows_startup_approved(&buf[..len as usize])
        }
    }

    pub fn query_system_state() -> LaunchAtLoginState {
        if has_run_entry() {
            if is_startup_approved() {
                LaunchAtLoginState::Enabled
            } else {
                LaunchAtLoginState::DisabledBySystem
            }
        } else if std::env::current_exe()
            .ok()
            .and_then(|exe| installed_windows_executable(&exe))
            .is_none()
        {
            LaunchAtLoginState::UnsupportedDevBuild
        } else {
            LaunchAtLoginState::Disabled
        }
    }

    pub fn set_system_state(enabled: bool) -> Result<bool, String> {
        let subkey = wide(RUN_KEY);
        let value = wide(WINDOWS_RUN_VALUE);
        if !enabled {
            let mut key: HKEY = null_mut();
            unsafe {
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    KEY_SET_VALUE,
                    &mut key,
                ) == ERROR_SUCCESS
                {
                    let _ = RegDeleteValueW(key, value.as_ptr());
                    RegCloseKey(key);
                }
            }
            return Ok(false);
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let Some(installed) = installed_windows_executable(&exe) else {
            return Err("development binary cannot be registered for login start".to_string());
        };
        let command = wide(&windows_run_command(&installed));
        let mut key: HKEY = null_mut();
        unsafe {
            let status = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut key);
            if status != ERROR_SUCCESS {
                return Err(format!("RegCreateKeyW failed: {status}"));
            }
            let bytes = std::slice::from_raw_parts(
                command.as_ptr().cast::<u8>(),
                command.len() * std::mem::size_of::<u16>(),
            );
            let set = RegSetValueExW(
                key,
                value.as_ptr(),
                0,
                REG_SZ,
                bytes.as_ptr(),
                bytes.len() as u32,
            );
            RegCloseKey(key);
            if set != ERROR_SUCCESS {
                return Err(format!("RegSetValueExW failed: {set}"));
            }
        }
        Ok(true)
    }
}

#[cfg(target_os = "windows")]
pub use windows_reg::{query_system_state, set_system_state};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn query_system_state() -> LaunchAtLoginState {
    LaunchAtLoginState::UnsupportedDevBuild
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn set_system_state(_enabled: bool) -> Result<bool, String> {
    Err("launch at login is unsupported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_dev_binaries_translocation_volumes_and_accepts_installed_paths() {
        for bad_mac in [
            "/Users/dev/desk2pet/target/debug/pet-desktop",
            "/Users/dev/desk2pet/target/aarch64-apple-darwin/release/desk2pet.app/Contents/MacOS/desk2pet",
            "/private/var/folders/xx/T/AppTranslocation/ABC/d/desk2pet.app/Contents/MacOS/desk2pet",
            "/Volumes/desk2pet/desk2pet.app/Contents/MacOS/desk2pet",
        ] {
            assert!(
                installed_macos_executable(Path::new(bad_mac)).is_none(),
                "{bad_mac}"
            );
        }
        assert_eq!(
            installed_macos_executable(Path::new(
                "/Applications/desk2pet.app/Contents/MacOS/desk2pet"
            )),
            Some(PathBuf::from(
                "/Applications/desk2pet.app/Contents/MacOS/desk2pet"
            ))
        );
        for bad_win in [
            r"C:\repo\target\release\pet-desktop.exe",
            r"C:\repo\target\x86_64-pc-windows-msvc\release\desk2pet.exe",
            r"C:\repo\target\dist-profile\desk2pet.exe",
        ] {
            assert!(
                installed_windows_executable(Path::new(bad_win)).is_none(),
                "{bad_win}"
            );
        }
        assert_eq!(
            installed_windows_executable(Path::new(r"C:\Program Files\desk2pet\desk2pet.exe")),
            Some(PathBuf::from(r"C:\Program Files\desk2pet\desk2pet.exe"))
        );
    }

    #[test]
    fn macos_plist_has_run_at_load_without_keep_alive() {
        let plist = macos_login_plist(
            MACOS_LOGIN_LABEL,
            Path::new("/Applications/desk2pet.app/Contents/MacOS/desk2pet"),
        );
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(!plist.contains("KeepAlive"));
    }

    #[test]
    fn windows_command_quotes_spaces_and_parses_startup_approved() {
        let cmd = windows_run_command(Path::new(r"C:\Program Files\desk2pet\desk2pet.exe"));
        assert_eq!(
            cmd,
            r#""C:\Program Files\desk2pet\desk2pet.exe" --autostart"#
        );
        assert!(parse_windows_startup_approved(&[]));
        assert!(parse_windows_startup_approved(&[0x02, 0, 0, 0]));
        assert!(!parse_windows_startup_approved(&[0x03, 0, 0, 0]));
        assert!(!parse_windows_startup_approved(&[0x07, 0, 0, 0]));
    }

    #[test]
    fn macos_plist_round_trip_in_isolated_home() {
        let home = std::env::temp_dir().join(format!("desk2pet-login-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dev_exe = Path::new("/repo/target/debug/pet-desktop");
        let app_exe = Path::new("/Applications/desk2pet.app/Contents/MacOS/desk2pet");
        assert_eq!(
            query_macos_plist(&home, dev_exe),
            LaunchAtLoginState::UnsupportedDevBuild
        );
        assert!(apply_macos_plist(&home, dev_exe, true).is_err());
        assert_eq!(
            query_macos_plist(&home, app_exe),
            LaunchAtLoginState::Disabled
        );
        assert_eq!(apply_macos_plist(&home, app_exe, true), Ok(true));
        assert_eq!(
            query_macos_plist(&home, app_exe),
            LaunchAtLoginState::Enabled
        );
        let moved_exe = Path::new("/Users/me/Applications/desk2pet.app/Contents/MacOS/desk2pet");
        assert_eq!(
            query_macos_plist(&home, moved_exe),
            LaunchAtLoginState::Disabled
        );
        assert_eq!(apply_macos_plist(&home, app_exe, false), Ok(false));
        assert_eq!(
            query_macos_plist(&home, app_exe),
            LaunchAtLoginState::Disabled
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
