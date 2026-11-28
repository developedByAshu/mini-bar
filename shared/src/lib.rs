//! What Mini Bar decides without AppKit: the saved choices, the small screen rule and the icon
//! choices. The `mac` crate only draws and wires them up.

pub mod glyph;
pub mod icon;
pub mod rules;
pub mod settings;
pub mod update;

/// The app version, for the About page.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
