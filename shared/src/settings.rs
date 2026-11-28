//! The saved choices, as plain "key=value" lines like NetSpeedGauge and Juice Bar, so a hand edit is easy.

use crate::icon::IconStyle;
use crate::update::UpdateCheck;
use std::collections::BTreeMap;
use std::path::PathBuf;

const FILE_NAME: &str = "settings.txt";
const TEMP_FILE_NAME: &str = "settings.txt.tmp";

/// Seconds before shown icons tuck away again; 0 keeps them shown until the next click.
pub const REHIDE_SECONDS_DEFAULT: u32 = 10;
pub const REHIDE_SECONDS_MIN: u32 = 0;
pub const REHIDE_SECONDS_MAX: u32 = 60;
/// The delays the Behaviour page steps through: short ones one by one for quick hands, then wider gaps.
pub const REHIDE_CHOICES: [u32; 11] = [0, 1, 2, 3, 5, 10, 15, 20, 30, 45, 60];

/// A screen narrower than this, in points, counts as small.
pub const SMALL_SCREEN_POINTS_DEFAULT: u32 = 1600;
pub const SMALL_SCREEN_POINTS_MIN: u32 = 1000;
pub const SMALL_SCREEN_POINTS_MAX: u32 = 3000;
pub const SMALL_SCREEN_POINTS_STEP: u32 = 100;

/// The menu's text size in points, as NetSpeedGauge's: the whole menu scales from it.
pub const MENU_FONT_POINTS_DEFAULT: u32 = 10;
pub const MENU_FONT_POINTS_MIN: u32 = 7;
pub const MENU_FONT_POINTS_MAX: u32 = 16;

/// The Bar's and the List's sizes, in the same points as the menu's text. Each has its own setting: the
/// slim Bar needs to be larger than the menus to be easy to hit, and the List scales like a menu.
pub const BAR_POINTS_DEFAULT: u32 = 12;
pub const LIST_POINTS_DEFAULT: u32 = 11;

/// Where an app's menu bar icons live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    /// Always on the bar.
    #[default]
    Shown,
    /// Tucked away until the Mini Bar icon is clicked.
    Hidden,
    /// Tucked away until the Mini Bar icon is Option-clicked.
    AlwaysHidden,
}

impl Section {
    pub fn from_number(number: u8) -> Self {
        match number {
            1 => Self::Hidden,
            2 => Self::AlwaysHidden,
            _ => Self::Shown,
        }
    }

    pub fn number(self) -> u8 {
        self as u8
    }
}

/// How the tucked away apps show when the Mini Bar icon is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShowAs {
    /// A strip of icons just under the menu bar.
    #[default]
    Bar,
    /// A drop-down list of icons and names.
    List,
}

impl ShowAs {
    pub fn from_number(number: u8) -> Self {
        if number == 1 {
            Self::List
        } else {
            Self::Bar
        }
    }

    pub fn number(self) -> u8 {
        self as u8
    }
}

/// The look of Mini Bar's own windows, as NetSpeedGauge's: 0 follows the Mac, 1 light, 2 dark.
pub const WINDOW_THEMES: [&str; 3] = ["Same as system", "Light", "Dark"];

/// What the user chose.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Seconds before shown icons tuck away again; 0 means never on its own.
    pub rehide_seconds: u32,
    /// Resting the pointer on the Mini Bar icon shows the hidden icons, as a click does.
    pub shows_on_hover: bool,
    /// On a small screen the hidden icons tuck away at once and always come back after the delay.
    pub hides_on_small_screens: bool,
    /// The width, in points, from which a screen counts as large (below it, small).
    pub small_screen_points: u32,
    /// On a large screen the Show on click apps stay on the bar; Never show apps stay hidden.
    pub shows_all_on_large_screens: bool,
    /// The look of the Mini Bar icon.
    pub icon_style: IconStyle,
    /// App bundle id to its section. Apps not listed are shown.
    pub sections: BTreeMap<String, Section>,
    /// The menu's text size, 7 to 12 points.
    pub menu_font_points: u32,
    /// Bar or List.
    pub show_as: ShowAs,
    /// The Bar's size, 7 to 16 points.
    pub bar_points: u32,
    /// The List's size, 7 to 16 points.
    pub list_points: u32,
    /// The user's order for the Bar, the List and the Items page, by bundle id. Apps not in it come
    /// after, by name.
    pub order: Vec<String>,
    /// 0 same as system, 1 light, 2 dark.
    pub window_theme: u8,
    /// The settings window stays above other apps.
    pub keeps_windows_on_top: bool,
    /// How often to look for a new release.
    pub update_check: UpdateCheck,
    /// When the last check ran, in seconds since 1970. 0 means never.
    pub last_update_check: u64,
    /// Off in tests and previews, so they never touch the real file.
    pub is_saved_to_disk: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            rehide_seconds: REHIDE_SECONDS_DEFAULT,
            shows_on_hover: false,
            hides_on_small_screens: true,
            small_screen_points: SMALL_SCREEN_POINTS_DEFAULT,
            shows_all_on_large_screens: false,
            icon_style: IconStyle::default(),
            sections: BTreeMap::new(),
            menu_font_points: MENU_FONT_POINTS_DEFAULT,
            show_as: ShowAs::default(),
            bar_points: BAR_POINTS_DEFAULT,
            list_points: LIST_POINTS_DEFAULT,
            order: Vec::new(),
            window_theme: 0,
            keeps_windows_on_top: false,
            update_check: UpdateCheck::default(),
            last_update_check: 0,
            is_saved_to_disk: true,
        }
    }
}

/// Returns the folder that holds the settings.
pub fn data_folder() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Library/Application Support/MiniBar")
}

/// Reads a number and keeps it inside its range; a broken value falls back to the default.
fn number_in(value: &str, default: u32, min: u32, max: u32) -> u32 {
    value.parse().unwrap_or(default).clamp(min, max)
}

impl Settings {
    /// Returns the settings as text, one choice per line.
    pub fn to_text(&self) -> String {
        let mut lines = vec![
            format!("rehide_seconds={}", self.rehide_seconds),
            format!("shows_on_hover={}", u8::from(self.shows_on_hover)),
            format!("hides_on_small_screens={}", u8::from(self.hides_on_small_screens)),
            format!("small_screen_points={}", self.small_screen_points),
            format!("shows_all_on_large_screens={}", u8::from(self.shows_all_on_large_screens)),
            format!("icon_style={}", self.icon_style.number()),
            format!("menu_font_points={}", self.menu_font_points),
            format!("show_as={}", self.show_as.number()),
            format!("bar_points={}", self.bar_points),
            format!("list_points={}", self.list_points),
            format!("order={}", self.order.join(",")),
            format!("window_theme={}", self.window_theme),
            format!("keeps_windows_on_top={}", u8::from(self.keeps_windows_on_top)),
            format!("update_check={}", self.update_check.number()),
            format!("last_update_check={}", self.last_update_check),
        ];
        // Shown is the default, so only the apps the user tucked away are written.
        lines.extend(self.sections.iter().filter(|(_, section)| **section != Section::Shown).map(|(id, section)| format!("section.{id}={}", section.number())));
        lines.join("\n") + "\n"
    }

    /// Reads settings from text. Unknown or broken lines are skipped, so an old file still loads.
    pub fn from_text(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let (key, value) = (key.trim(), value.trim());
            match key {
                "rehide_seconds" => settings.rehide_seconds = number_in(value, REHIDE_SECONDS_DEFAULT, REHIDE_SECONDS_MIN, REHIDE_SECONDS_MAX),
                "shows_on_hover" => settings.shows_on_hover = value == "1",
                "hides_on_small_screens" => settings.hides_on_small_screens = value == "1",
                "small_screen_points" => settings.small_screen_points = number_in(value, SMALL_SCREEN_POINTS_DEFAULT, SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX),
                "shows_all_on_large_screens" => settings.shows_all_on_large_screens = value == "1",
                "icon_style" => settings.icon_style = IconStyle::from_number(value.parse().unwrap_or(0)),
                "menu_font_points" => settings.menu_font_points = number_in(value, MENU_FONT_POINTS_DEFAULT, MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX),
                "bar_points" => settings.bar_points = number_in(value, BAR_POINTS_DEFAULT, MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX),
                "list_points" => settings.list_points = number_in(value, LIST_POINTS_DEFAULT, MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX),
                "show_as" => settings.show_as = ShowAs::from_number(value.parse().unwrap_or(0)),
                "order" => settings.order = value.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect(),
                "window_theme" => settings.window_theme = number_in(value, 0, 0, 2) as u8,
                "keeps_windows_on_top" => settings.keeps_windows_on_top = value == "1",
                "update_check" => settings.update_check = UpdateCheck::from_number(value.parse().unwrap_or(1)),
                "last_update_check" => settings.last_update_check = value.parse().unwrap_or(0),
                _ => {
                    if let Some(id) = key.strip_prefix("section.") {
                        let section = Section::from_number(value.parse().unwrap_or(0));
                        if !id.is_empty() && section != Section::Shown {
                            settings.sections.insert(id.to_string(), section);
                        }
                    }
                }
            }
        }
        settings
    }

    /// Returns an app's section; apps never placed are shown.
    pub fn section_of(&self, bundle_id: &str) -> Section {
        self.sections.get(bundle_id).copied().unwrap_or_default()
    }

    /// Places an app in a section. Shown removes it from the list, as that is the default.
    pub fn set_section(&mut self, bundle_id: &str, section: Section) {
        if section == Section::Shown {
            self.sections.remove(bundle_id);
        } else {
            self.sections.insert(bundle_id.to_string(), section);
        }
    }

    /// Loads the saved choices, or the defaults when there are none yet.
    pub fn load() -> Self {
        std::fs::read_to_string(data_folder().join(FILE_NAME)).map_or_else(|_| Self::default(), |text| Self::from_text(&text))
    }

    /// Saves through a temporary file, so a crash cannot damage the choices. Previews skip this.
    pub fn save(&self) {
        if !self.is_saved_to_disk {
            return;
        }
        let folder = data_folder();
        let temp_path = folder.join(TEMP_FILE_NAME);
        if std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&temp_path, self.to_text())).is_ok() {
            let _ = std::fs::rename(&temp_path, folder.join(FILE_NAME));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips() {
        let mut sections = BTreeMap::new();
        sections.insert("com.example.one".to_string(), Section::Hidden);
        sections.insert("com.example.two".to_string(), Section::AlwaysHidden);
        let settings = Settings {
            rehide_seconds: 25,
            shows_on_hover: true,
            hides_on_small_screens: false,
            small_screen_points: 1400,
            shows_all_on_large_screens: true,
            icon_style: IconStyle::Eye,
            sections,
            menu_font_points: 11,
            show_as: ShowAs::List,
            bar_points: 14,
            list_points: 8,
            order: vec!["com.example.two".to_string(), "com.example.one".to_string()],
            window_theme: 2,
            keeps_windows_on_top: true,
            update_check: UpdateCheck::Weekly,
            last_update_check: 1_790_000_000,
            is_saved_to_disk: true,
        };
        assert_eq!(Settings::from_text(&settings.to_text()), settings);
    }

    #[test]
    fn empty_text_gives_defaults() {
        assert_eq!(Settings::from_text(""), Settings::default());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let settings = Settings::from_text("rehide_seconds=900\nsmall_screen_points=10\nmenu_font_points=40\nbar_points=2\n");
        assert_eq!(settings.rehide_seconds, REHIDE_SECONDS_MAX);
        assert_eq!(settings.small_screen_points, SMALL_SCREEN_POINTS_MIN);
        assert_eq!(settings.menu_font_points, MENU_FONT_POINTS_MAX);
        assert_eq!(settings.bar_points, MENU_FONT_POINTS_MIN);
    }

    #[test]
    fn shown_is_never_written_and_never_kept() {
        let mut settings = Settings::default();
        settings.set_section("com.example.one", Section::Hidden);
        settings.set_section("com.example.one", Section::Shown);
        assert!(settings.sections.is_empty());
        assert_eq!(Settings::from_text("section.com.example.one=0\nsection.=1\n").sections.len(), 0);
    }

    #[test]
    fn broken_and_unknown_lines_are_skipped() {
        let settings = Settings::from_text("rehide_seconds=soon\nnot a line\nold_key=3\nicon_style=99\n");
        assert_eq!(settings.rehide_seconds, REHIDE_SECONDS_DEFAULT);
        assert_eq!(settings.icon_style, IconStyle::default());
    }
}
