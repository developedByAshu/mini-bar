//! The Settings window, copied from Juice Bar's (itself NetSpeedGauge's): a sidebar of pages, a fixed
//! header, and rows in rounded cards. It exists only while open. Every change applies at once.
//!
//! The one rule that keeps it alive: never hold the WINDOW borrow across an AppKit call that can call
//! back. State changes inside `with_window`; anything that can call back runs after the borrow is dropped.

use crate::apps::{self, MenuBarApp};
use crate::canvas::{self, mix, Align, Font, WEIGHT_REGULAR, WEIGHT_SEMIBOLD};
use crate::delegate::{main_thread, start_timer};
use crate::surface::{self, SettingsView, KEY_ESCAPE};
use crate::theme::{apply_title_bar, current_theme, dark_theme, draw_made_with_love, light_theme, Theme};
use crate::{app, startup, status_icon};
use minibar_shared::icon::{IconStyle, ICON_STYLES};
use minibar_shared::settings::{
    Section, Settings, MENU_FONT_POINTS_MAX, MENU_FONT_POINTS_MIN, REHIDE_SECONDS_MAX, REHIDE_SECONDS_MIN, REHIDE_SECONDS_STEP, SMALL_SCREEN_POINTS_MAX, SMALL_SCREEN_POINTS_MIN,
    SMALL_SCREEN_POINTS_STEP,
};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSImage, NSWindow, NSWorkspace};
use objc2_foundation::{NSString, NSTimer, NSURL};
use std::cell::RefCell;

const WINDOW_TITLE: &str = "Mini Bar Settings";
const WIDTH: i32 = 680;
const HEIGHT: i32 = 640;
const SIDEBAR_WIDTH: i32 = 176;
const MARGIN: i32 = 20;
const HEADER_HEIGHT: i32 = 62;
const ROW_HEIGHT: i32 = 50;
const ROW_GAP: i32 = 4;
const SECTION_GAP: i32 = 34;
const NOTE_HEIGHT: i32 = 46;
const ABOUT_CARD_HEIGHT: i32 = 96;
const APP_TILE: i32 = 64;
const APP_FRIDGE_SIZE: i32 = 40;
const APP_ICON_SIZE: i32 = 24;
const PRIVACY_LINE: i32 = 26;
const PRIVACY_HEADER_HEIGHT: i32 = 68;
const LOCK_TILE: i32 = 40;
const CARD_RADIUS: i32 = 6;
const NAV_TOP: i32 = 62;
const NAV_ROW: i32 = 40;
// Space each side of a segment's text, as in Juice Bar.
const SEGMENT_PADDING: i32 = 8;
const TOGGLE_WIDTH: i32 = 40;
const CONFIRM_WIDTH: i32 = 400;
const CONFIRM_HEIGHT: i32 = 184;
const BUTTON_HEIGHT: i32 = 30;
const RESET_NOTE_SECONDS: f64 = 4.0;
const ICON_MINUS: &str = "minus";
const ICON_PLUS: &str = "plus";
const DISABLED_FILL: f32 = 0.35;
const DISABLED_TEXT: f32 = 0.5;
const ICON_CHECK: &str = "checkmark";
const ICON_DONE: &str = "checkmark.circle.fill";
const ICON_LOCK: &str = "lock.fill";
const ICON_RESET: &str = "arrow.counterclockwise";
const ICON_WARNING: &str = "exclamationmark.triangle.fill";
const ACCESSIBILITY_PANE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// The pages in the sidebar, with their icon and title, in NetSpeedGauge's order where they match.
const PAGES: [(&str, &str); 5] = [
    ("gearshape", "General"),
    ("menubar.rectangle", "Items"),
    ("paintbrush", "Appearance"),
    ("slider.horizontal.3", "Behaviour"),
    ("info.circle", "About"),
];
pub const ITEMS_PAGE: usize = 1;
const APPEARANCE_PAGE: usize = 2;
const BEHAVIOUR_PAGE: usize = 3;

const SECTION_OPTIONS: [&str; 3] = ["Always show", "Show on click", "Never show"];
/// Space kept between an app's name and its section choice.
const NAME_GAP: i32 = 16;

/// What Mini Bar does and does not do with data, shown on the About page.
const PRIVACY_LINES: [&str; 4] = [
    "Nothing leaves this Mac. It never connects to the internet.",
    "It only reads which apps have menu bar icons, never what they show.",
    "Your choices are stored only on this computer.",
    "No account, no tracking, no ads and no servers.",
];

const APP_NAME: &str = "Mini Bar";
const DEVELOPER_NAME: &str = "Ashutosh Anand";
const DEVELOPER_ORIGIN: &str = "From India";
const APP_TAGLINE: &str = "Tucks menu bar icons away behind one small icon.";
const RESET_DETAIL: [&str; 2] = ["Every app goes back to Always show, and the delay, hover,", "small screen, icon and text size settings to their defaults."];

/// One row on a page.
#[derive(Clone, Copy)]
enum Row {
    Section(&'static str),
    Note(&'static str),
    LaunchAtLogin,
    Rehide,
    ShowOnHover,
    /// Shown only when the app runs from outside Applications.
    InstallWarning,
    /// Shown only without the Accessibility permission.
    AccessCard,
    ItemList,
    IconStyle,
    MenuTextSize,
    HideOnSmallScreens,
    SmallScreenWidth,
    ResetAll,
    AboutCard,
    Privacy,
    Developer,
}

const GENERAL_ROWS: &[Row] = &[Row::InstallWarning, Row::Section("Startup"), Row::LaunchAtLogin, Row::Section("Showing icons"), Row::Rehide, Row::ShowOnHover];
const ITEMS_ROWS: &[Row] = &[
    Row::Section("Menu bar apps"),
    Row::Note("Show on click: out when you click the Mini Bar icon.\nNever show: out only when you Option-click it."),
    Row::AccessCard,
    Row::ItemList,
];
const APPEARANCE_ROWS: &[Row] = &[Row::Section("Menu bar icon"), Row::IconStyle, Row::Section("Menu"), Row::MenuTextSize];
const BEHAVIOUR_ROWS: &[Row] = &[Row::Section("Small screens"), Row::HideOnSmallScreens, Row::SmallScreenWidth, Row::Section("Reset"), Row::ResetAll];
const ABOUT_ROWS: &[Row] = &[Row::AboutCard, Row::Section("Privacy"), Row::Privacy, Row::Section("Know your developer"), Row::Developer];

fn page_rows(page: usize) -> &'static [Row] {
    match page {
        0 => GENERAL_ROWS,
        ITEMS_PAGE => ITEMS_ROWS,
        APPEARANCE_PAGE => APPEARANCE_ROWS,
        BEHAVIOUR_PAGE => BEHAVIOUR_ROWS,
        _ => ABOUT_ROWS,
    }
}

/// What a click on an area does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Page(usize),
    ToggleLaunchAtLogin,
    SetRehide(u32),
    ToggleHover,
    AskAccess,
    SetSection(usize, u8),
    SetIcon(u8),
    SetMenuFont(u32),
    ToggleSmallScreens,
    SetSmallWidth(u32),
    AskReset,
    CancelReset,
    ConfirmReset,
}

#[derive(Clone, Copy)]
struct HitArea {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    action: Action,
}

/// The pointer to show over a spot.
pub enum Cursor {
    Arrow,
    Hand,
    Text,
}

struct Fonts {
    body: Font,
    strong: Font,
    small: Font,
    title: Font,
}

impl Fonts {
    fn new() -> Self {
        Self {
            body: Font::system(10.0, WEIGHT_REGULAR),
            strong: Font::system(10.0, WEIGHT_SEMIBOLD),
            small: Font::system(9.0, WEIGHT_REGULAR),
            title: Font::system(16.0, WEIGHT_SEMIBOLD),
        }
    }
}

/// One app row on the Items page.
#[derive(Clone)]
struct ListedApp {
    bundle_id: String,
    name: String,
    icon: Option<Retained<NSImage>>,
    is_running: bool,
}

/// Lists the running apps with menu bar icons, then any app placed earlier that is not running now,
/// so its choice can still be changed.
fn listed_apps(settings: &Settings) -> Vec<ListedApp> {
    let running: Vec<MenuBarApp> = apps::menu_bar_apps();
    let mut listed: Vec<ListedApp> = running.into_iter().map(|app| ListedApp { bundle_id: app.bundle_id, name: app.name, icon: app.icon, is_running: true }).collect();
    for id in settings.sections.keys() {
        if !listed.iter().any(|app| &app.bundle_id == id) {
            let name = id.rsplit('.').next().unwrap_or(id).to_string();
            listed.push(ListedApp { bundle_id: id.clone(), name, icon: None, is_running: false });
        }
    }
    listed
}

/// What a click asks for once the WINDOW borrow is dropped.
#[derive(Default)]
struct Effects {
    apply: Option<Settings>,
    starts_done_timer: bool,
    opens_access: bool,
}

struct SettingsWindow {
    window: Retained<NSWindow>,
    view: Retained<SettingsView>,
    settings: Settings,
    apps: Vec<ListedApp>,
    has_access: bool,
    fonts: Fonts,
    theme: Theme,
    page: usize,
    scroll: i32,
    content_height: i32,
    hits: Vec<HitArea>,
    hover: Option<Action>,
    is_confirming_reset: bool,
    is_reset_done: bool,
    done_timer: Option<Retained<NSTimer>>,
}

thread_local! {
    static WINDOW: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

/// Runs `action` on the open window's state. Returns None when there is no window or it is already borrowed.
fn with_window<T>(action: impl FnOnce(&mut SettingsWindow) -> T) -> Option<T> {
    WINDOW.with(|cell| cell.try_borrow_mut().ok().and_then(|mut state| state.as_mut().map(action)))
}

fn content_left() -> i32 {
    SIDEBAR_WIDTH + MARGIN - 4
}

fn content_width() -> i32 {
    WIDTH - SIDEBAR_WIDTH - MARGIN * 2 + 4
}

fn privacy_height() -> i32 {
    PRIVACY_HEADER_HEIGHT + PRIVACY_LINE * PRIVACY_LINES.len() as i32 + 20
}

/// Splits a note into its two lines.
fn split_note(text: &'static str) -> (&'static str, &'static str) {
    text.split_once('\n').unwrap_or((text, ""))
}

fn rehide_label(seconds: u32) -> String {
    if seconds == 0 {
        "Never".to_string()
    } else {
        format!("{seconds} s")
    }
}

impl SettingsWindow {
    fn add_hit(&mut self, x: i32, y: i32, width: i32, height: i32, action: Action) {
        self.hits.push(HitArea { x, y, width, height, action });
    }

    fn is_hover(&self, action: Action) -> bool {
        self.hover == Some(action)
    }

    fn invalidate(&self) {
        self.view.setNeedsDisplay(true);
    }

    /// Returns how tall a row is, gap below included. Rows that do not apply take no room.
    fn row_height(&self, row: Row) -> i32 {
        match row {
            Row::Section(_) => SECTION_GAP + 8,
            Row::Note(_) => NOTE_HEIGHT,
            Row::InstallWarning if apps::runs_from_applications() => 0,
            Row::AccessCard if self.has_access => 0,
            Row::ItemList => self.apps.len().max(1) as i32 * (ROW_HEIGHT + ROW_GAP),
            Row::AboutCard => ABOUT_CARD_HEIGHT + ROW_GAP,
            Row::Privacy => privacy_height() + ROW_GAP,
            _ => ROW_HEIGHT + ROW_GAP,
        }
    }

    /// Paints the window: the page first, then the fixed header and sidebar over anything scrolled under them.
    fn draw(&mut self) {
        let theme = self.theme;
        self.hits.clear();
        canvas::round_rect(0, 0, WIDTH, HEIGHT, 0.0, theme.background);
        self.draw_page();
        self.hits.retain(|hit| hit.y + hit.height > HEADER_HEIGHT);
        canvas::round_rect(SIDEBAR_WIDTH, 0, WIDTH - SIDEBAR_WIDTH, HEADER_HEIGHT, 0.0, theme.background);
        canvas::text(SIDEBAR_WIDTH + MARGIN - 4, 20, PAGES[self.page].1, &self.fonts.title, theme.text, Align::Left);
        self.draw_sidebar();
        self.draw_scrollbar();
        if self.is_confirming_reset {
            self.draw_confirm_card();
        }
    }

    fn draw_sidebar(&mut self) {
        let theme = self.theme;
        canvas::round_rect(0, 0, SIDEBAR_WIDTH, HEIGHT, 0.0, mix(theme.background, theme.card, 0.45));
        canvas::text(18, 22, APP_NAME, &self.fonts.strong, theme.muted, Align::Left);
        for (position, (icon, label)) in PAGES.iter().enumerate() {
            let y = NAV_TOP + position as i32 * NAV_ROW;
            let (x, width, height) = (8, SIDEBAR_WIDTH - 16, NAV_ROW - 4);
            let is_selected = position == self.page;
            let action = Action::Page(position);
            if is_selected || self.is_hover(action) {
                let fill = if is_selected { theme.selected } else { mix(theme.background, theme.selected, 0.5) };
                canvas::round_rect(x, y, width, height, CARD_RADIUS as f32, fill);
            }
            if is_selected {
                canvas::round_rect(x, y + 10, 3, height - 20, 2.0, theme.accent);
            }
            canvas::symbol(x + 20, y + height / 2, icon, 10.0, if is_selected { theme.text } else { theme.muted });
            let font = if is_selected { &self.fonts.strong } else { &self.fonts.body };
            canvas::text(x + 38, y + 9, label, font, theme.text, Align::Left);
            self.add_hit(x, y, width, height, action);
        }
        draw_made_with_love(SIDEBAR_WIDTH / 2, HEIGHT - 34, &self.fonts.small, theme.muted);
    }

    fn draw_scrollbar(&self) {
        let view = HEIGHT - HEADER_HEIGHT;
        if self.content_height <= view {
            return;
        }
        let thumb_height = (view * view / self.content_height).max(30);
        let thumb_y = HEADER_HEIGHT + (view - thumb_height) * self.scroll / (self.content_height - view).max(1);
        canvas::round_rect(WIDTH - 7, thumb_y, 3, thumb_height, 2.0, mix(self.theme.background, self.theme.muted, 0.5));
    }

    /// Draws every row of the current page, top to bottom, and works out how tall the page is.
    fn draw_page(&mut self) {
        let (left, width) = (content_left(), content_width());
        let mut y = HEADER_HEIGHT - self.scroll;
        for row in page_rows(self.page) {
            if self.row_height(*row) > 0 {
                self.draw_row(*row, left, y, width);
            }
            y += self.row_height(*row);
        }
        self.content_height = y + self.scroll - HEADER_HEIGHT + MARGIN;
    }

    fn row_card(&self, left: i32, y: i32, width: i32, height: i32) {
        canvas::round_rect(left, y, width, height, CARD_RADIUS as f32, self.theme.card);
    }

    /// Draws a row's label, with its hint under it when there is one.
    fn row_label(&self, left: i32, y: i32, label: &str, hint: &str) {
        let theme = self.theme;
        let x = left + 14;
        if hint.is_empty() {
            canvas::text(x, y + 15, label, &self.fonts.body, theme.text, Align::Left);
        } else {
            canvas::text(x, y + 7, label, &self.fonts.body, theme.text, Align::Left);
            canvas::text(x, y + 27, hint, &self.fonts.small, theme.muted, Align::Left);
        }
    }

    fn draw_row(&mut self, row: Row, left: i32, y: i32, width: i32) {
        let theme = self.theme;
        match row {
            Row::Section(title) => canvas::text(left + 2, y + 14, title, &self.fonts.strong, theme.text, Align::Left),
            Row::Note(text) => {
                let (first, second) = split_note(text);
                canvas::text(left + 2, y + 2, first, &self.fonts.small, theme.muted, Align::Left);
                canvas::text(left + 2, y + 19, second, &self.fonts.small, theme.muted, Align::Left);
            }
            Row::LaunchAtLogin => {
                let is_on = startup::is_enabled();
                self.draw_toggle_row(left, y, width, ("Open at login", "Opens Mini Bar when you log in"), is_on, Action::ToggleLaunchAtLogin);
            }
            Row::Rehide => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Tuck icons away again after", "Never keeps them out until you click again");
                let seconds = self.settings.rehide_seconds;
                let label = rehide_label(seconds);
                self.draw_stepper(left + width - 14, y, (seconds, &label), (REHIDE_SECONDS_MIN, REHIDE_SECONDS_MAX, REHIDE_SECONDS_STEP), true, Action::SetRehide);
            }
            Row::ShowOnHover => {
                let is_on = self.settings.shows_on_hover;
                self.draw_toggle_row(left, y, width, ("Show on hover", "Resting the pointer on the Mini Bar icon shows hidden icons"), is_on, Action::ToggleHover);
            }
            Row::InstallWarning => {
                self.row_card(left, y, width, ROW_HEIGHT);
                canvas::symbol(left + 22, y + ROW_HEIGHT / 2, ICON_WARNING, 10.0, theme.danger);
                canvas::text(left + 36, y + 7, "Move Mini Bar to Applications", &self.fonts.body, theme.text, Align::Left);
                canvas::text(left + 36, y + 27, "macOS keeps the Mini Bar icon on the bar only from there", &self.fonts.small, theme.muted, Align::Left);
            }
            Row::AccessCard => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Allow Accessibility for a tidy list", "So Mini Bar can tell which apps have menu bar icons");
                let fill = if self.is_hover(Action::AskAccess) { theme.button_hover } else { theme.button };
                self.draw_button(left + width - 14, y + (ROW_HEIGHT - BUTTON_HEIGHT) / 2, "Allow", (fill, theme.text), Action::AskAccess);
            }
            Row::ItemList => self.draw_item_list(left, y, width),
            Row::IconStyle => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Icon", "");
                let labels: Vec<&str> = ICON_STYLES.iter().map(|style| style.label()).collect();
                let chosen = self.settings.icon_style.number();
                self.draw_segments(left + width - 14, y, &labels, chosen, Action::SetIcon);
                self.draw_icon_preview(left + 50, y, self.settings.icon_style);
            }
            Row::MenuTextSize => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Menu text size", "The right-click menu scales with it");
                let points = self.settings.menu_font_points;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX, 1), true, Action::SetMenuFont);
            }
            Row::HideOnSmallScreens => {
                let is_on = self.settings.hides_on_small_screens;
                self.draw_toggle_row(left, y, width, ("Auto-hide on small screens", "Tucks icons away at once and always brings them back in"), is_on, Action::ToggleSmallScreens);
            }
            Row::SmallScreenWidth => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "A screen is small below", "Your laptop's own screen is usually 1512 pt wide");
                let points = self.settings.small_screen_points;
                let is_on = self.settings.hides_on_small_screens;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX, SMALL_SCREEN_POINTS_STEP), is_on, Action::SetSmallWidth);
            }
            Row::ResetAll => self.draw_reset_row(left, y, width),
            Row::AboutCard => self.draw_about_card(left, y, width),
            Row::Developer => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, DEVELOPER_NAME, DEVELOPER_ORIGIN);
            }
            Row::Privacy => {
                self.row_card(left, y, width, privacy_height());
                self.draw_privacy_header(left, y, width);
                for (position, line) in PRIVACY_LINES.iter().enumerate() {
                    let line_y = y + PRIVACY_HEADER_HEIGHT + 10 + position as i32 * PRIVACY_LINE;
                    canvas::symbol(left + 20, line_y + 10, ICON_CHECK, 8.0, theme.accent);
                    canvas::text(left + 36, line_y, line, &self.fonts.body, theme.text, Align::Left);
                }
            }
        }
    }

    /// Draws the chosen icon, open, after the "Icon" label, so the choice is seen as it looks on the bar.
    fn draw_icon_preview(&self, x: i32, y: i32, style: IconStyle) {
        if let Some(image) = status_icon::icon_image(style, false) {
            let tinted = tinted(&image, self.theme.text);
            canvas::image(x, y + (ROW_HEIGHT - 16) / 2, 16, &tinted);
        }
    }

    /// Draws one row per app: its icon, name and state, and the section choice.
    fn draw_item_list(&mut self, left: i32, y: i32, width: i32) {
        let theme = self.theme;
        if self.apps.is_empty() {
            self.row_card(left, y, width, ROW_HEIGHT);
            self.row_label(left, y, "No menu bar apps found yet", "Apps that put icons in the menu bar show up here");
            return;
        }
        for (index, listed) in self.apps.clone().iter().enumerate() {
            let row_y = y + index as i32 * (ROW_HEIGHT + ROW_GAP);
            self.row_card(left, row_y, width, ROW_HEIGHT);
            let icon_x = left + 14;
            match &listed.icon {
                Some(icon) => canvas::image(icon_x, row_y + (ROW_HEIGHT - APP_ICON_SIZE) / 2, APP_ICON_SIZE, icon),
                None => canvas::round_rect(icon_x, row_y + (ROW_HEIGHT - APP_ICON_SIZE) / 2, APP_ICON_SIZE, APP_ICON_SIZE, CARD_RADIUS as f32, theme.button),
            }
            let text_x = icon_x + APP_ICON_SIZE + 10;
            let room = left + width - 14 - self.segments_width(&SECTION_OPTIONS) - NAME_GAP - text_x;
            let hint = if listed.is_running { listed.bundle_id.as_str() } else { "Not running now" };
            canvas::text(text_x, row_y + 7, &fitted(&listed.name, &self.fonts.body, room), &self.fonts.body, theme.text, Align::Left);
            canvas::text(text_x, row_y + 27, &fitted(hint, &self.fonts.small, room), &self.fonts.small, theme.muted, Align::Left);
            let chosen = self.settings.section_of(&listed.bundle_id).number();
            self.draw_segments(left + width - 14, row_y, &SECTION_OPTIONS, chosen, move |choice| Action::SetSection(index, choice));
        }
    }

    /// Draws a row with a label, a hint and a toggle. The whole card takes the click, as in NetSpeedGauge.
    fn draw_toggle_row(&mut self, left: i32, y: i32, width: i32, (label, hint): (&str, &str), is_on: bool, action: Action) {
        self.row_card(left, y, width, ROW_HEIGHT);
        self.row_label(left, y, label, hint);
        self.draw_toggle(left + width - 14, y, ROW_HEIGHT, is_on);
        self.add_hit(left, y, width, ROW_HEIGHT, action);
    }

    fn draw_toggle(&self, right: i32, y: i32, row_height: i32, is_on: bool) {
        let theme = self.theme;
        let (width, height) = (TOGGLE_WIDTH, 20);
        let (x, top) = (right - width, y + (row_height - height) / 2);
        if is_on {
            canvas::round_rect(x, top, width, height, height as f32 / 2.0, theme.accent);
        } else {
            canvas::round_rect(x, top, width, height, height as f32 / 2.0, theme.muted);
            canvas::round_rect(x + 1, top + 1, width - 2, height - 2, (height - 2) as f32 / 2.0, theme.card);
        }
        let knob = 12;
        let knob_x = if is_on { x + width - knob - 4 } else { x + 4 };
        let on_knob = if theme.is_dark { 0x1B1B1B } else { 0xFFFFFF };
        let knob_color = if is_on { on_knob } else { theme.muted };
        canvas::round_rect(knob_x, top + (height - knob) / 2, knob, knob, knob as f32 / 2.0, knob_color);
    }

    /// Returns how wide a segmented choice with these options is.
    fn segments_width(&self, options: &[&str]) -> i32 {
        options.iter().map(|option| canvas::text_width(option, &self.fonts.strong) + SEGMENT_PADDING * 2).sum()
    }

    /// Draws a segmented choice ending at `right`, as NetSpeedGauge's: the chosen option on a raised pill.
    fn draw_segments(&mut self, right: i32, y: i32, options: &[&str], chosen: u8, action_for: impl Fn(u8) -> Action) {
        let theme = self.theme;
        let widths: Vec<i32> = options.iter().map(|option| canvas::text_width(option, &self.fonts.strong) + SEGMENT_PADDING * 2).collect();
        let total: i32 = widths.iter().sum();
        let (height, top) = (32, y + 9);
        let mut x = right - total;
        let radius = CARD_RADIUS as f32;
        canvas::round_rect(x, top, total, height, radius, theme.segment_track_on_card);
        let inset = 3;
        for (position, option) in options.iter().enumerate() {
            let segment = widths[position];
            let action = action_for(position as u8);
            let is_selected = usize::from(chosen) == position;
            if is_selected {
                canvas::round_rect(x + inset, top + inset, segment - inset * 2, height - inset * 2, radius - inset as f32 / 2.0, theme.segment_selected);
            }
            let color = if is_selected || self.is_hover(action) { theme.text } else { theme.muted };
            let font = if is_selected { &self.fonts.strong } else { &self.fonts.body };
            canvas::text(x + segment / 2, top + 6, option, font, color, Align::Center);
            self.add_hit(x, top, segment, height, action);
            x += segment;
        }
    }

    /// Draws a minus and plus pair around the value, as NetSpeedGauge's size stepper. At either end of its
    /// range, or while the row is switched off, a button looks switched off and cannot be clicked.
    fn draw_stepper(&mut self, right: i32, y: i32, (value, label): (u32, &str), (min, max, step): (u32, u32, u32), is_enabled: bool, action_for: fn(u32) -> Action) {
        let theme = self.theme;
        let (size, top) = (30, y + 10);
        let value_width = 76;
        let plus_x = right - size;
        let minus_x = plus_x - value_width - size;
        let buttons = [(minus_x, ICON_MINUS, value.saturating_sub(step).max(min), is_enabled && value > min), (plus_x, ICON_PLUS, (value + step).min(max), is_enabled && value < max)];
        for (x, icon, new_value, is_active) in buttons {
            let action = action_for(new_value);
            let radius = CARD_RADIUS as f32;
            if is_active {
                let fill = if self.is_hover(action) { theme.button_hover } else { theme.button };
                canvas::round_rect(x, top, size, size, radius, fill);
                canvas::symbol(x + size / 2, top + size / 2, icon, 8.0, theme.text);
                self.add_hit(x, top, size, size, action);
            } else {
                canvas::round_rect(x, top, size, size, radius, mix(theme.card, theme.button, DISABLED_FILL));
                canvas::symbol(x + size / 2, top + size / 2, icon, 8.0, mix(theme.card, theme.muted, DISABLED_TEXT));
            }
        }
        let color = if is_enabled { theme.text } else { mix(theme.card, theme.muted, DISABLED_TEXT) };
        canvas::text(minus_x + size + value_width / 2, top + 5, label, &self.fonts.body, color, Align::Center);
    }

    /// Draws a button whose right edge is at `right` and returns its width.
    fn draw_button(&mut self, right: i32, y: i32, label: &str, (fill, text): (u32, u32), action: Action) -> i32 {
        let width = canvas::text_width(label, &self.fonts.body) + 28;
        canvas::round_rect(right - width, y, width, BUTTON_HEIGHT, CARD_RADIUS as f32, fill);
        canvas::text(right - width / 2, y + 5, label, &self.fonts.body, text, Align::Center);
        self.add_hit(right - width, y, width, BUTTON_HEIGHT, action);
        width
    }

    /// Draws the reset row. Just after a reset its hint turns into a green "done" line for a few seconds.
    fn draw_reset_row(&mut self, left: i32, y: i32, width: i32) {
        let theme = self.theme;
        self.row_card(left, y, width, ROW_HEIGHT);
        if self.is_reset_done {
            canvas::text(left + 14, y + 7, "Every setting", &self.fonts.body, theme.text, Align::Left);
            canvas::symbol(left + 20, y + 27 + self.fonts.small.box_height / 2, ICON_DONE, 8.0, theme.good);
            canvas::text(left + 30, y + 27, "Done. Every setting is back to its default.", &self.fonts.small, theme.good, Align::Left);
        } else {
            self.row_label(left, y, "Every setting", "Every app back to Always show, and every choice to its default");
        }
        let fill = if self.is_hover(Action::AskReset) { theme.button_hover } else { theme.button };
        self.draw_button(left + width - 14, y + (ROW_HEIGHT - BUTTON_HEIGHT) / 2, "Reset all", (fill, theme.text), Action::AskReset);
    }

    /// Draws the app card: the fridge on a tinted tile, the name, a line about it and the version.
    fn draw_about_card(&self, left: i32, y: i32, width: i32) {
        let theme = self.theme;
        self.row_card(left, y, width, ABOUT_CARD_HEIGHT);
        let (tile_x, tile_y) = (left + 16, y + (ABOUT_CARD_HEIGHT - APP_TILE) / 2);
        canvas::round_rect(tile_x, tile_y, APP_TILE, APP_TILE, 14.0, mix(theme.card, theme.accent, 0.14));
        canvas::fridge(tile_x + (APP_TILE - APP_FRIDGE_SIZE) / 2, tile_y + (APP_TILE - APP_FRIDGE_SIZE) / 2, APP_FRIDGE_SIZE, theme.text, true);
        let x = tile_x + APP_TILE + 16;
        let version = format!("Version {}", minibar_shared::APP_VERSION);
        canvas::text(x, y + 14, APP_NAME, &self.fonts.title, theme.text, Align::Left);
        canvas::text(x, y + 46, APP_TAGLINE, &self.fonts.body, theme.muted, Align::Left);
        canvas::text(x, y + 68, &version, &self.fonts.small, theme.muted, Align::Left);
    }

    /// Draws the top of the privacy card: a lock on a tinted tile, its promise, and a dividing line.
    fn draw_privacy_header(&self, left: i32, y: i32, width: i32) {
        let theme = self.theme;
        let (tile_x, tile_y) = (left + 14, y + 14);
        canvas::round_rect(tile_x, tile_y, LOCK_TILE, LOCK_TILE, (CARD_RADIUS + 2) as f32, mix(theme.card, theme.accent, 0.18));
        canvas::symbol(tile_x + LOCK_TILE / 2, tile_y + LOCK_TILE / 2, ICON_LOCK, 13.0, theme.accent);
        let text_x = tile_x + LOCK_TILE + 12;
        canvas::text(text_x, tile_y + 1, "Your data stays with you", &self.fonts.strong, theme.text, Align::Left);
        canvas::text(text_x, tile_y + 21, "Private and stored only on this Mac", &self.fonts.small, theme.muted, Align::Left);
        canvas::round_rect(left + 14, y + PRIVACY_HEADER_HEIGHT, width - 28, 1, 0.0, theme.border);
    }

    /// Dims the window and draws the reset question on a card in the middle. Only its two buttons take clicks.
    fn draw_confirm_card(&mut self) {
        let theme = self.theme;
        self.hits.clear();
        canvas::fade_round_rect(0, 0, WIDTH, HEIGHT, 0.0, 0x000000, if theme.is_dark { 0.5 } else { 0.25 });
        let (x, y) = ((WIDTH - CONFIRM_WIDTH) / 2, (HEIGHT - CONFIRM_HEIGHT) / 2 - 20);
        let radius = (CARD_RADIUS + 4) as f32;
        canvas::round_rect(x - 1, y - 1, CONFIRM_WIDTH + 2, CONFIRM_HEIGHT + 2, radius + 1.0, theme.border);
        canvas::round_rect(x, y, CONFIRM_WIDTH, CONFIRM_HEIGHT, radius, theme.card);
        let (tile_x, tile_y) = (x + 20, y + 20);
        canvas::round_rect(tile_x, tile_y, LOCK_TILE, LOCK_TILE, (CARD_RADIUS + 2) as f32, mix(theme.card, theme.danger, 0.16));
        canvas::symbol(tile_x + LOCK_TILE / 2, tile_y + LOCK_TILE / 2, ICON_RESET, 13.0, theme.danger);
        let text_x = tile_x + LOCK_TILE + 12;
        canvas::text(text_x, tile_y + 1, "Reset all settings?", &self.fonts.strong, theme.text, Align::Left);
        canvas::text(text_x, tile_y + 21, "This cannot be undone", &self.fonts.small, theme.muted, Align::Left);
        for (position, line) in RESET_DETAIL.iter().enumerate() {
            canvas::text(x + 20, y + 76 + position as i32 * 20, line, &self.fonts.body, theme.text, Align::Left);
        }
        let button_y = y + CONFIRM_HEIGHT - 20 - BUTTON_HEIGHT;
        let right = x + CONFIRM_WIDTH - 20;
        let reset_fill = if self.is_hover(Action::ConfirmReset) { mix(theme.danger, 0x000000, 0.12) } else { theme.danger };
        let reset_width = self.draw_button(right, button_y, "Reset", (reset_fill, 0xFFFFFF), Action::ConfirmReset);
        let cancel_fill = if self.is_hover(Action::CancelReset) { theme.button_hover } else { theme.button };
        self.draw_button(right - reset_width - 10, button_y, "Cancel", (cancel_fill, theme.text), Action::CancelReset);
    }

    /// Changes the state for a click and returns what must happen once the borrow is dropped.
    fn handle_click(&mut self, x: i32, y: i32) -> Effects {
        let mut effects = Effects::default();
        let Some(action) = self.action_at(x, y) else {
            return effects;
        };
        match action {
            Action::Page(page) => {
                self.page = page;
                self.scroll = 0;
            }
            Action::ToggleLaunchAtLogin => startup::set_enabled(!startup::is_enabled()),
            Action::SetRehide(seconds) => {
                self.settings.rehide_seconds = seconds.clamp(REHIDE_SECONDS_MIN, REHIDE_SECONDS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::ToggleHover => {
                self.settings.shows_on_hover = !self.settings.shows_on_hover;
                effects.apply = Some(self.settings.clone());
            }
            Action::AskAccess => effects.opens_access = true,
            Action::SetSection(index, choice) => {
                let Some(id) = self.apps.get(index).map(|listed| listed.bundle_id.clone()) else {
                    return effects;
                };
                self.settings.set_section(&id, Section::from_number(choice));
                effects.apply = Some(self.settings.clone());
            }
            Action::SetIcon(choice) => {
                self.settings.icon_style = IconStyle::from_number(choice);
                effects.apply = Some(self.settings.clone());
            }
            Action::SetMenuFont(points) => {
                self.settings.menu_font_points = points.clamp(MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::ToggleSmallScreens => {
                self.settings.hides_on_small_screens = !self.settings.hides_on_small_screens;
                effects.apply = Some(self.settings.clone());
            }
            Action::SetSmallWidth(points) => {
                self.settings.small_screen_points = points.clamp(SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::AskReset => {
                self.is_confirming_reset = true;
                self.is_reset_done = false;
            }
            Action::CancelReset => self.is_confirming_reset = false,
            Action::ConfirmReset => {
                let fresh = Settings { is_saved_to_disk: self.settings.is_saved_to_disk, ..Settings::default() };
                self.settings = fresh.clone();
                self.is_confirming_reset = false;
                self.is_reset_done = true;
                effects = Effects { apply: Some(fresh), starts_done_timer: true, ..Effects::default() };
            }
        }
        self.hover = None;
        self.invalidate();
        effects
    }

    /// Returns what is under the mouse. The newest areas sit on top, so they are checked first.
    fn action_at(&self, x: i32, y: i32) -> Option<Action> {
        self.hits.iter().rev().find(|hit| x >= hit.x && x < hit.x + hit.width && y >= hit.y && y < hit.y + hit.height).map(|hit| hit.action)
    }
}

/// Returns a template image filled with one colour, for drawing it inside the window.
fn tinted(image: &NSImage, rgb: u32) -> Retained<NSImage> {
    let source = objc2_foundation::NSCopying::copy(image);
    let size = image.size();
    let handler = block2::RcBlock::new(move |bounds: objc2_foundation::NSRect| -> objc2::runtime::Bool {
        source.drawInRect_fromRect_operation_fraction(bounds, objc2_foundation::NSRect::ZERO, objc2_app_kit::NSCompositingOperation::SourceOver, 1.0);
        canvas::color(rgb).set();
        objc2_app_kit::NSRectFillUsingOperation(bounds, objc2_app_kit::NSCompositingOperation::SourceAtop);
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &handler)
}

/// Returns the text as it fits in `room`, cut with an ellipsis when it does not.
fn fitted(text: &str, font: &Font, room: i32) -> String {
    if canvas::text_width(text, font) <= room {
        return text.to_string();
    }
    let mut kept: Vec<char> = text.chars().collect();
    while kept.len() > 1 {
        kept.pop();
        let shown = format!("{}…", kept.iter().collect::<String>().trim_end());
        if canvas::text_width(&shown, font) <= room {
            return shown;
        }
    }
    "…".to_string()
}

/// Saves the settings and applies them everywhere. If the app state is busy, it runs a moment later.
fn apply(settings: Settings) {
    if !app::apply_settings(settings.clone()) {
        dispatch2::DispatchQueue::main().exec_async(move || {
            app::apply_settings(settings);
        });
    }
}

/// Runs what a click asked for, with WINDOW unborrowed.
fn run_effects(effects: Effects) {
    if let Some(settings) = effects.apply {
        apply(settings);
    }
    if effects.opens_access {
        apps::ask_for_accessibility();
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_PANE)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
    if effects.starts_done_timer {
        let timer = start_timer(RESET_NOTE_SECONDS, sel!(hideResetNote:), false);
        with_window(|state| {
            if let Some(old) = state.done_timer.replace(timer) {
                old.invalidate();
            }
        });
    }
}

pub fn draw() {
    with_window(SettingsWindow::draw);
}

/// Reacts to the mouse moving and returns the pointer to show.
pub fn on_mouse_move(x: i32, y: i32) -> Cursor {
    with_window(|state| {
        let hover = state.action_at(x, y);
        if hover != state.hover {
            state.hover = hover;
            state.invalidate();
        }
        if hover.is_some() {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    })
    .unwrap_or(Cursor::Arrow)
}

pub fn on_mouse_exit() {
    with_window(|state| {
        state.hover = None;
        state.invalidate();
    });
}

pub fn on_click(x: i32, y: i32) {
    if let Some(effects) = with_window(|state| state.handle_click(x, y)) {
        run_effects(effects);
    }
}

/// Scrolls the page by the distance the trackpad or wheel reports.
pub fn on_scroll(delta: i32) {
    with_window(|state| {
        if state.is_confirming_reset {
            return;
        }
        let limit = (state.content_height - (HEIGHT - HEADER_HEIGHT)).max(0);
        state.scroll = (state.scroll - delta).clamp(0, limit);
        state.invalidate();
    });
}

/// Escape closes the confirm card if it is up, or else the window.
pub fn on_key(code: u16) {
    if code != KEY_ESCAPE {
        return;
    }
    let window = with_window(|state| {
        if state.is_confirming_reset {
            state.is_confirming_reset = false;
            state.invalidate();
            return None;
        }
        Some(state.window.clone())
    });
    if let Some(Some(window)) = window {
        window.close();
    }
}

/// Builds the window and its state without showing it.
fn build(settings: Settings, page: usize) -> Retained<NSWindow> {
    let (window, view) = surface::create_window(WIDTH, HEIGHT, WINDOW_TITLE);
    let theme = current_theme();
    apply_title_bar(&window, &theme);
    let apps = listed_apps(&settings);
    let state = SettingsWindow {
        window: window.clone(),
        view,
        settings,
        apps,
        has_access: apps::has_accessibility(),
        fonts: Fonts::new(),
        theme,
        page,
        scroll: 0,
        content_height: 0,
        hits: Vec::new(),
        hover: None,
        is_confirming_reset: false,
        is_reset_done: false,
        done_timer: None,
    };
    WINDOW.with(|cell| *cell.borrow_mut() = Some(state));
    window
}

/// Opens the settings window, or brings it forward if it is open.
pub fn open_settings() {
    open_settings_on(0);
}

/// Opens the settings window on a page, or brings it forward on that page if it is open.
pub fn open_settings_on(page: usize) {
    NSApplication::sharedApplication(main_thread()).activate();
    if let Some(window) = with_window(|state| {
        if page != 0 {
            state.page = page;
            state.invalidate();
        }
        state.window.clone()
    }) {
        window.makeKeyAndOrderFront(None);
        return;
    }
    let Some(settings) = app::settings() else {
        return;
    };
    let window = build(settings, page);
    window.center();
    sync_dock_entry();
    window.makeKeyAndOrderFront(None);
    // macOS can refuse the activation above, and a window asked to come forward then stays hidden.
    window.orderFrontRegardless();
}

/**
 * Puts the app in the Dock while Settings is open, so it can be found again, and takes it out when the
 * window closes. The menu bar item keeps running until the user quits. Copied from NetSpeedGauge.
 */
fn sync_dock_entry() {
    let application = NSApplication::sharedApplication(main_thread());
    let is_open = WINDOW.with(|cell| cell.try_borrow().map(|state| state.is_some()).unwrap_or(false));
    let wanted = if is_open { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory };
    if application.activationPolicy() == wanted {
        return;
    }
    application.setActivationPolicy(wanted);
    if wanted == NSApplicationActivationPolicy::Accessory {
        application.deactivate();
    } else {
        // Changing to having a Dock entry drops the focus the new window has just asked for.
        // SAFETY: the selector exists on every macOS version.
        let _: () = unsafe { objc2::msg_send![&*application, activateIgnoringOtherApps: true] };
    }
}

/// Forgets the window once it closes, so the next open shows fresh rows.
pub fn on_closed() {
    let closed = WINDOW.with(|cell| cell.try_borrow_mut().ok().and_then(|mut state| state.take()));
    if let Some(state) = closed {
        if let Some(timer) = &state.done_timer {
            timer.invalidate();
        }
        drop(state);
    }
    sync_dock_entry();
}

/// Hides the reset done cue a few seconds after a reset.
pub fn hide_reset_note() {
    with_window(|state| {
        state.is_reset_done = false;
        state.done_timer = None;
        state.invalidate();
    });
}

/// Follows the Mac switching between light and dark.
pub fn apply_theme() {
    let changed = with_window(|state| {
        state.theme = current_theme();
        state.invalidate();
        (state.window.clone(), state.theme)
    });
    if let Some((window, theme)) = changed {
        apply_title_bar(&window, &theme);
    }
}

/// Lists the apps again when one starts or quits, or when the window comes forward (say, after the
/// user allowed Accessibility in System Settings).
pub fn on_apps_changed() {
    let Some(settings) = with_window(|state| state.settings.clone()) else {
        return;
    };
    // Listing reads every app through Accessibility, so it runs with the borrow dropped.
    let listed = listed_apps(&settings);
    let has_access = apps::has_accessibility();
    with_window(|state| {
        state.apps = listed;
        state.has_access = has_access;
        state.invalidate();
    });
}

/// Paints a page in both looks to `<base>_dark.png` and `<base>_light.png` without showing the window, for checks.
pub fn capture_page_for_checks(page: usize, base: &str) -> bool {
    if with_window(|_| ()).is_none() {
        let Some(settings) = app::settings() else {
            return false;
        };
        build(settings, page);
    }
    let mut saved = true;
    for (name, is_dark) in [("dark", true), ("light", false)] {
        let view = with_window(|state| {
            state.page = page.min(PAGES.len() - 1);
            state.scroll = 0;
            state.theme = if is_dark { dark_theme() } else { light_theme() };
            state.view.clone()
        });
        saved &= view.is_some_and(|view| surface::capture_view(&view, &format!("{base}_{name}.png")));
    }
    saved
}
