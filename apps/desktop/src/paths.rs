use std::ffi::OsString;
use std::path::PathBuf;

const APP_DIR: &str = "desk2pet";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Windows,
    Other,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

pub fn resolve_data_dir(os: Os, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = var("DESK2PET_DATA_DIR") {
        return Some(dir);
    }
    let base = match os {
        Os::MacOs => var("HOME")?.join("Library/Application Support"),
        Os::Windows => var("LOCALAPPDATA").or_else(|| var("APPDATA"))?,
        Os::Other => match var("XDG_DATA_HOME").filter(|dir| dir.has_root()) {
            Some(dir) => dir,
            None => var("HOME")?.join(".local/share"),
        },
    };
    Some(base.join(APP_DIR))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    dir: PathBuf,
}

impl AppPaths {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn from_env() -> Option<Self> {
        resolve_data_dir(Os::current(), |name| std::env::var_os(name)).map(Self::at)
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn settings(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn settings_backup(&self) -> PathBuf {
        self.dir.join("settings.json.bak")
    }

    pub fn settings_temp(&self) -> PathBuf {
        self.dir.join("settings.json.tmp")
    }

    pub fn crashes(&self) -> PathBuf {
        self.dir.join("crashes.json")
    }

    pub fn instance_lock(&self) -> PathBuf {
        self.dir.join("instance.lock")
    }

    pub fn instance_endpoint(&self) -> PathBuf {
        self.dir.join("instance.endpoint")
    }
}
