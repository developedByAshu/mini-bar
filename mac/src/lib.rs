//! The Mac app: the Mini Bar icon, its menu, the settings window, and the helper that holds the hide.
//! The rules for what hides live in `minibar_shared`.

#[cfg(target_os = "macos")]
pub mod app;
#[cfg(target_os = "macos")]
pub mod apps;
#[cfg(target_os = "macos")]
pub mod assessment;
#[cfg(target_os = "macos")]
pub mod canvas;
#[cfg(target_os = "macos")]
pub mod delegate;
#[cfg(target_os = "macos")]
pub mod glyphs;
#[cfg(target_os = "macos")]
pub mod hider;
#[cfg(target_os = "macos")]
pub mod menu_ui;
#[cfg(target_os = "macos")]
pub mod reveal_ui;
#[cfg(target_os = "macos")]
pub mod sensors;
#[cfg(target_os = "macos")]
pub mod settings_ui;
pub mod startup;
#[cfg(target_os = "macos")]
pub mod status_icon;
#[cfg(target_os = "macos")]
pub mod surface;
#[cfg(target_os = "macos")]
pub mod theme;
#[cfg(target_os = "macos")]
pub mod updater;
