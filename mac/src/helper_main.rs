//! Mini Bar's helper: holds the macOS 27 hide that Mini Bar asks for.
//!
//! macOS 27 hides menu bar icons through MenuBarAgent's assessment mode, a private feature found by
//! Ice's maintained forks (Thaw, Barometer, Icey; GPLv3 like Mini Bar). A live assertion keeps only the
//! listed apps' icons (and the system's own) on the bar. The process holding it loses its own icons,
//! so Mini Bar runs this helper as a separate bundle and talks to it over stdin, one line per order:
//!
//! - `hide <id>,<id>,...` keeps only these apps' icons, replacing any hide already on
//! - `show` ends the hide, so every icon is back
//!
//! When Mini Bar quits or crashes its end of the pipe closes, the helper ends the hide and exits, so
//! icons can never stay hidden without Mini Bar running.

#[cfg(target_os = "macos")]
fn main() {
    minibar_mac::assessment::run_helper();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
