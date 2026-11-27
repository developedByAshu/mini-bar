//! The looks the Mini Bar icon can take. Each has a closed form, shown while icons are tucked away,
//! and an open form, shown while they are out.

/// The look of the Mini Bar icon, picked in Appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconStyle {
    /// A small fridge, drawn by the app: door shut while hidden, swung open on its left hinge while shown.
    #[default]
    MiniBar,
    /// Three dots in a circle.
    Dots,
    /// An eye, crossed out while hidden.
    Eye,
    /// A stack of squares.
    Stack,
    /// A small dot, the smallest footprint.
    Dot,
}

/// Every style, in the order the picker shows them.
pub const ICON_STYLES: [IconStyle; 5] = [IconStyle::MiniBar, IconStyle::Dots, IconStyle::Eye, IconStyle::Stack, IconStyle::Dot];

impl IconStyle {
    pub fn from_number(number: u8) -> Self {
        ICON_STYLES.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub fn number(self) -> u8 {
        self as u8
    }

    /// The picker's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::MiniBar => "Mini Bar",
            Self::Dots => "Dots",
            Self::Eye => "Eye",
            Self::Stack => "Stack",
            Self::Dot => "Dot",
        }
    }

    /// The SF Symbol for this style, or None for the fridge the app draws itself.
    pub fn symbol(self, is_open: bool) -> Option<&'static str> {
        match (self, is_open) {
            (Self::MiniBar, _) => None,
            (Self::Dots, false) => Some("ellipsis.circle"),
            (Self::Dots, true) => Some("ellipsis.circle.fill"),
            (Self::Eye, false) => Some("eye.slash"),
            (Self::Eye, true) => Some("eye"),
            (Self::Stack, false) => Some("square.stack.3d.up"),
            (Self::Stack, true) => Some("square.stack.3d.up.fill"),
            (Self::Dot, false) => Some("circle"),
            (Self::Dot, true) => Some("circle.fill"),
        }
    }
}

/// The fridge, in a 16 by 16 box with y up, as line segments and a body. Kept here so the menu bar icon
/// and the About tile draw the same shape.
pub mod fridge {
    pub const BOX: (f64, f64) = (16.0, 16.0);
    pub const LINE_WIDTH: f64 = 1.4;
    /// The body: x, y, width, height, corner radius.
    pub const BODY: (f64, f64, f64, f64, f64) = (3.0, 1.5, 10.0, 13.0, 1.8);
    /// Closed: the handle down the right side of the door.
    pub const HANDLE: [(f64, f64); 2] = [(10.6, 6.0), (10.6, 10.0)];
    /// Open: the door, hinged on the body's left edge and swung out towards the viewer, so its free edge
    /// stands a little taller than the hinge. Drawn as a closed outline.
    pub const DOOR: [(f64, f64); 4] = [(3.0, 1.5), (3.0, 14.5), (0.6, 15.6), (0.6, 0.4)];
    /// Open: the handle, now on the door's free edge.
    pub const DOOR_HANDLE: [(f64, f64); 2] = [(1.5, 6.4), (1.5, 9.6)];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        for style in ICON_STYLES {
            assert_eq!(IconStyle::from_number(style.number()), style);
        }
    }

    #[test]
    fn unknown_number_falls_back_to_mini_bar() {
        assert_eq!(IconStyle::from_number(42), IconStyle::MiniBar);
    }

    #[test]
    fn every_symbol_style_has_both_forms() {
        for style in ICON_STYLES.into_iter().filter(|style| *style != IconStyle::MiniBar) {
            assert!(style.symbol(false).is_some() && style.symbol(true).is_some());
            assert_ne!(style.symbol(false), style.symbol(true));
        }
    }
}
