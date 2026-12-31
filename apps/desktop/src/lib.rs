pub mod backend;
pub mod crash_guard;
mod fsio;
pub mod host;
pub mod i18n;
pub mod instance;
pub mod menu;
pub mod menu_dispatch;
pub mod mock;
pub mod native;
pub mod paths;
#[cfg(target_os = "macos")]
pub mod platform_macos;
#[cfg(target_os = "windows")]
pub mod platform_windows;
pub mod settings;
pub mod shortcut;
pub mod store;
