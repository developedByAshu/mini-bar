//! The Settings window, copied from Juice Bar's (itself NetSpeedGauge's): a sidebar of pages, a fixed
//! header, and rows in rounded cards. It exists only while open. Every change applies at once.
//!
//! The one rule that keeps it alive: never hold the WINDOW borrow across an AppKit call that can call
//! back. State changes inside `with_window`; anything that can call back runs after the borrow is dropped.

use crate::apps::{self, MenuBarApp};
use crate::canvas::{self, mix, Align, Font, WEIGHT_REGULAR, WEIGHT_SEMIBOLD};
use crate::delegate::{main_thread, start_timer};
use crate::surface::{self, SettingsView, KEY_ESCAPE};
use crate::delegate::delegate;
use crate::theme::{apply_title_bar, current_theme, dark_theme, draw_made_with_love, light_theme, set_theme_choice, Theme};
use crate::{app, startup, status_icon, updater};
use minibar_shared::rules::{is_system_owned, next_rehide, sort_by_order};
use minibar_shared::update::{UpdateCheck, UPDATE_CHECKS};
use minibar_shared::icon::{IconStyle, ICON_STYLES};
use minibar_shared::settings::{
    Section, Settings, ShowAs, WINDOW_THEMES, MENU_FONT_POINTS_MAX, MENU_FONT_POINTS_MIN, REHIDE_SECONDS_DEFAULT, REHIDE_SECONDS_MAX, REHIDE_SECONDS_MIN, SMALL_SCREEN_POINTS_MAX, SMALL_SCREEN_POINTS_MIN,
    SMALL_SCREEN_POINTS_STEP,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{sel, MainThreadOnly, Message};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSControlStateValueOff, NSControlStateValueOn, NSFocusRingType, NSImage, NSMenu, NSMenuItem, NSTextAlignment, NSTextField, NSWindow, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL};
use std::cell::RefCell;

const WINDOW_TITLE: &str = "Mini Bar Settings";
const WIDTH: i32 = 720;
const HEIGHT: i32 = 720;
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
const ICON_CHOOSER: &str = "chevron.up.chevron.down";
const ICON_GRIP: &str = "line.3.horizontal";
/// How far, in points, the pointer moves with the button down before a press on a row becomes a drag.
const DRAG_START: i32 = 4;
/// How strongly a Show on click row takes the accent colour, and how far a Never show row fades.
const ON_CLICK_TINT: f32 = 0.10;
const NEVER_SHOW_FADE: f32 = 0.55;
const NEVER_SHOW_ICON: f64 = 0.45;
/// Window levels, as NetSpeedGauge's: normal, and floating above other apps.
const WINDOW_LEVEL_NORMAL: isize = 0;
const WINDOW_LEVEL_FLOATING: isize = 3;
const SHOW_AS_OPTIONS: [&str; 2] = ["Bar", "List"];
const SCREEN_RECORDING_PANE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const ACCESSIBILITY_PANE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// The pages in the sidebar, with their icon and title, in NetSpeedGauge's order where they match.
const PAGES: [(&str, &str); 5] = [
    ("gearshape", "General"),
    ("paintbrush", "Appearance"),
    ("menubar.rectangle", "Items"),
    ("slider.horizontal.3", "Behaviour"),
    ("info.circle", "About"),
];
const APPEARANCE_PAGE: usize = 1;
pub const ITEMS_PAGE: usize = 2;
const BEHAVIOUR_PAGE: usize = 3;

const SECTION_OPTIONS: [&str; 3] = ["Always show", "Show on click", "Never show"];
/// Space kept between an app's name and its section choice.
const NAME_GAP: i32 = 16;

/// What Mini Bar does and does not do with data, shown on the About page.
const PRIVACY_LINES: [&str; 4] = [
    "Checks GitHub for updates, sending only the app name. GitHub sees your IP.",
    "With Screen Recording on, it captures only the icons it tucks away.",
    "Your choices are stored only on this computer.",
    "No account, no tracking, no ads and no servers.",
];

const APP_NAME: &str = "Mini Bar";
const DEVELOPER_NAME: &str = "Ashutosh Anand";
const DEVELOPER_ORIGIN: &str = "From India";
const APP_TAGLINE: &str = "Tucks menu bar icons away behind one small icon.";
const RESET_PAGE_DETAIL: [&str; 2] = ["Every choice goes back to its default.", "Your apps keep their sections and their order."];
const RESET_DETAIL: [&str; 2] = ["Every app goes back to Always show, the order is cleared,", "and every other setting goes back to its default."];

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
    /// Shown only without the Screen Recording permission.
    ScreenCard,
    ItemList,
    IconStyle,
    MenuTextSize,
    BarSize,
    ListSize,
    SmallScreenWidth,
    ShowAllOnLargeScreens,
    ResetAll,
    /// Resets every choice except where the apps go, as NetSpeedGauge's "Reset this page".
    ResetPage,
    ShowAs,
    WindowTheme,
    KeepOnTop,
    UpdateSchedule,
    UpdateNow,
    AboutCard,
    Privacy,
    Developer,
}

const GENERAL_ROWS: &[Row] = &[
    Row::InstallWarning,
    Row::Section("Startup"),
    Row::LaunchAtLogin,
    Row::Section("Updates"),
    Row::UpdateSchedule,
    Row::UpdateNow,
];
const ITEMS_ROWS: &[Row] = &[
    Row::Section("Menu bar apps"),
    Row::Note("Show on click: in the Bar or List on a click. Never show: on an Option-click.\nDrag a row to move it; the Bar and the List follow this order."),
    Row::AccessCard,
    Row::ScreenCard,
    Row::ItemList,
];
const APPEARANCE_ROWS: &[Row] = &[
    Row::Section("Theme"),
    Row::WindowTheme,
    Row::Section("Menu bar icon"),
    Row::IconStyle,
    Row::Section("Bar and List"),
    Row::ShowAs,
    Row::BarSize,
    Row::ListSize,
    Row::Section("Menu"),
    Row::MenuTextSize,
];
const BEHAVIOUR_ROWS: &[Row] = &[
    Row::Section("Hidden apps"),
    Row::ShowOnHover,
    Row::Rehide,
    Row::Section("Windows"),
    Row::KeepOnTop,
    Row::Section("Screen size"),
    Row::ShowAllOnLargeScreens,
    Row::SmallScreenWidth,
    Row::Section("Reset"),
    Row::ResetPage,
    Row::ResetAll,
];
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
    AskScreen,
    /// Opens the section drop-down of the app on row N.
    ChooseSection(usize),
    SetShowAs(u8),
    SetWindowTheme(u8),
    ToggleKeepOnTop,
    SetUpdateCheck(u8),
    CheckNow,
    ResetPage,
    SetIcon(u8),
    SetMenuFont(u32),
    SetBarSize(u32),
    SetListSize(u32),
    ToggleLargeScreens,
    SetSmallWidth(u32),
    /// A click on the width's value: type a width instead of stepping to it.
    EditWidth,
    AskReset,
    /// Asks before "Reset settings only", as before "Reset all".
    AskResetPage,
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
    sort_by_order(&mut listed, &settings.order, |app| &app.bundle_id, |app| app.name.clone());
    // An app of macOS saved by an older version is left out: its items always stay on the bar.
    for id in settings.sections.keys().filter(|id| !is_system_owned(id)) {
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
    opens_screen_access: bool,
    /// The app row whose drop-down opens, and where: its left and bottom in the view.
    opens_section_menu: Option<(usize, i32, i32)>,
    applies_theme: bool,
    window_level: Option<isize>,
    checks_updates: bool,
    /// The width value to type into: its left, top, width and height in the view.
    edits_width: Option<(i32, i32, i32, i32)>,
}

struct SettingsWindow {
    window: Retained<NSWindow>,
    view: Retained<SettingsView>,
    settings: Settings,
    apps: Vec<ListedApp>,
    has_access: bool,
    has_screen_access: bool,
    fonts: Fonts,
    theme: Theme,
    page: usize,
    scroll: i32,
    content_height: i32,
    hits: Vec<HitArea>,
    hover: Option<Action>,
    is_confirming_reset: bool,
    /// Where the app list starts on screen, scroll included, for finding the row under the pointer.
    list_top: i32,
    /// The Items row under a press, and where the press began.
    row_press: Option<(usize, i32)>,
    /// The row being dragged: from which slot, to which slot, and how far it has moved.
    row_drag: Option<(usize, usize, i32)>,
    /// The confirm card is for "Settings only" rather than "Reset all".
    is_confirming_page: bool,
    /// The reset row showing its "done" cue, for a few seconds after a reset.
    reset_done: Option<Action>,
    done_timer: Option<Retained<NSTimer>>,
    /// The box over the "Large screen from" value while a width is being typed.
    width_field: Option<Retained<NSTextField>>,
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

/// A stepper's button size, its value's width, and how far below the row's top it sits.
const STEPPER_BUTTON: i32 = 30;
const STEPPER_VALUE_WIDTH: i32 = 76;
const STEPPER_TOP: i32 = 10;

/// Returns where a stepper whose right edge is `right` shows its value: left, top, width and height.
fn stepper_value_area(right: i32, y: i32) -> (i32, i32, i32, i32) {
    let left = right - STEPPER_BUTTON - STEPPER_VALUE_WIDTH;
    (left, y + STEPPER_TOP, STEPPER_VALUE_WIDTH, STEPPER_BUTTON)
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
            Row::ScreenCard if self.has_screen_access => 0,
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
                let hint = format!("Never waits for your next click; {REHIDE_SECONDS_DEFAULT} s on a small screen");
                self.row_label(left, y, "Hide an opened app again after", &hint);
                let seconds = self.settings.rehide_seconds;
                let label = rehide_label(seconds);
                self.draw_stepper_to(left + width - 14, y, &label, (next_rehide(seconds, false), next_rehide(seconds, true)), true, Action::SetRehide);
            }
            Row::ShowOnHover => {
                let is_on = self.settings.shows_on_hover;
                self.draw_toggle_row(left, y, width, ("Open on hover", "Resting the pointer on the Mini Bar icon opens the Bar or List"), is_on, Action::ToggleHover);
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
            Row::ScreenCard => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Allow Screen Recording for real icons", "The Bar and List then show each app's own menu bar icon");
                let fill = if self.is_hover(Action::AskScreen) { theme.button_hover } else { theme.button };
                self.draw_button(left + width - 14, y + (ROW_HEIGHT - BUTTON_HEIGHT) / 2, "Allow", (fill, theme.text), Action::AskScreen);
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
                self.row_label(left, y, "Right-click menu size", "Settings and Quit");
                let points = self.settings.menu_font_points;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX, 1), true, Action::SetMenuFont);
            }
            Row::BarSize => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Bar size", "The strip of icons a click opens");
                let points = self.settings.bar_points;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX, 1), true, Action::SetBarSize);
            }
            Row::ListSize => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "List size", "The list of icons and names a click opens");
                let points = self.settings.list_points;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX, 1), true, Action::SetListSize);
            }
            Row::ShowAllOnLargeScreens => {
                let is_on = self.settings.shows_all_on_large_screens;
                let hint = "Show on click apps stay on the bar from the width below";
                self.draw_toggle_row(left, y, width, ("Show all icons on large screens", hint), is_on, Action::ToggleLargeScreens);
            }
            Row::SmallScreenWidth => {
                self.row_card(left, y, width, ROW_HEIGHT);
                let hint = main_screen_width().map_or_else(String::new, |width| format!("This screen is {width} pt wide"));
                self.row_label(left, y, "Large screen from", &hint);
                let points = self.settings.small_screen_points;
                self.draw_stepper(left + width - 14, y, (points, &format!("{points} pt")), (SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX, SMALL_SCREEN_POINTS_STEP), true, Action::SetSmallWidth);
                let (left, top, value_width, height) = stepper_value_area(left + width - 14, y);
                self.add_hit(left, top, value_width, height, Action::EditWidth);
            }
            Row::ResetAll => self.draw_reset_row(left, y, width, ("Every setting", "Every app back to Always show, and every choice to its default"), "Reset all", Action::AskReset),
            Row::ResetPage => self.draw_reset_row(left, y, width, ("Settings only", "Every choice back to its default; your apps stay where they are"), "Reset", Action::AskResetPage),
            Row::ShowAs => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Show hidden apps as", "Bar: icons in a strip. List: icons with their names");
                let chosen = self.settings.show_as.number();
                self.draw_segments(left + width - 14, y, &SHOW_AS_OPTIONS, chosen, Action::SetShowAs);
            }
            Row::WindowTheme => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Mini Bar windows", "");
                let chosen = self.settings.window_theme;
                self.draw_segments(left + width - 14, y, &WINDOW_THEMES, chosen, Action::SetWindowTheme);
            }
            Row::KeepOnTop => {
                let is_on = self.settings.keeps_windows_on_top;
                self.draw_toggle_row(left, y, width, ("Keep windows on top", "Settings stays above other apps"), is_on, Action::ToggleKeepOnTop);
            }
            Row::UpdateSchedule => {
                self.row_card(left, y, width, ROW_HEIGHT);
                self.row_label(left, y, "Check for updates", "");
                let labels: Vec<&str> = UPDATE_CHECKS.iter().map(|check| check.label()).collect();
                let chosen = self.settings.update_check.number();
                self.draw_segments(left + width - 14, y, &labels, chosen, Action::SetUpdateCheck);
            }
            Row::UpdateNow => {
                self.row_card(left, y, width, ROW_HEIGHT);
                let status = updater::status_text();
                let room = width - 28 - canvas::text_width("Check now", &self.fonts.body) - 28 - NAME_GAP;
                self.row_label(left, y, "Mini Bar updates", &fitted(&status, &self.fonts.small, room));
                let button_y = y + (ROW_HEIGHT - BUTTON_HEIGHT) / 2;
                if updater::is_busy() {
                    let width_now = canvas::text_width("Check now", &self.fonts.body) + 28;
                    canvas::round_rect(left + width - 14 - width_now, button_y, width_now, BUTTON_HEIGHT, CARD_RADIUS as f32, mix(theme.card, theme.button, DISABLED_FILL));
                    canvas::text(left + width - 14 - width_now / 2, button_y + 5, "Check now", &self.fonts.body, mix(theme.card, theme.muted, DISABLED_TEXT), Align::Center);
                } else {
                    let fill = if self.is_hover(Action::CheckNow) { theme.button_hover } else { theme.button };
                    self.draw_button(left + width - 14, button_y, "Check now", (fill, theme.text), Action::CheckNow);
                }
            }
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
            let tinted = canvas::tinted(&image, self.theme.text);
            canvas::image(x, y + (ROW_HEIGHT - 16) / 2, 16, &tinted);
        }
    }

    /// Draws one row per app: its icon, name and state, and the section choice.
    fn draw_item_list(&mut self, left: i32, y: i32, width: i32) {
        if self.apps.is_empty() {
            self.row_card(left, y, width, ROW_HEIGHT);
            self.row_label(left, y, "No menu bar apps found yet", "Apps that put icons in the menu bar show up here");
            return;
        }
        self.list_top = y;
        let apps = self.apps.clone();
        // While a row is dragged, the others close its gap and open one where it would land.
        let mut order: Vec<usize> = (0..apps.len()).collect();
        if let Some((from, to, _)) = self.row_drag {
            let moved = order.remove(from);
            order.insert(to.min(order.len()), moved);
        }
        for (slot, index) in order.iter().enumerate() {
            if self.row_drag.is_some_and(|(from, _, _)| from == *index) {
                continue;
            }
            self.draw_app_row(&apps[*index], *index, y + slot as i32 * (ROW_HEIGHT + ROW_GAP), left, width, false);
        }
        if let Some((from, _, shift)) = self.row_drag {
            let row_y = y + from as i32 * (ROW_HEIGHT + ROW_GAP) + shift;
            self.draw_app_row(&apps[from], from, row_y, left, width, true);
        }
    }

    /// Draws one app row: a grip, its icon, name and state, and the section drop-down. Rows keep the
    /// user's order whatever their section, so the section shows as the row's look instead: Always show
    /// is a plain card, Show on click takes a light accent tint, and Never show is faded. A lifted row is
    /// the one being dragged, drawn with an accent edge over the others.
    fn draw_app_row(&mut self, listed: &ListedApp, index: usize, row_y: i32, left: i32, width: i32, is_lifted: bool) {
        let theme = self.theme;
        let section = self.settings.section_of(&listed.bundle_id);
        let (fill, name_color, icon_strength) = match section {
            Section::Shown => (theme.card, theme.text, 1.0),
            Section::Hidden => (mix(theme.card, theme.accent, ON_CLICK_TINT), theme.text, 1.0),
            Section::AlwaysHidden => (mix(theme.card, theme.background, NEVER_SHOW_FADE), theme.muted, NEVER_SHOW_ICON),
        };
        if is_lifted {
            canvas::round_rect(left - 1, row_y - 1, width + 2, ROW_HEIGHT + 2, (CARD_RADIUS + 1) as f32, theme.accent);
        }
        canvas::round_rect(left, row_y, width, ROW_HEIGHT, CARD_RADIUS as f32, fill);
        canvas::symbol(left + 16, row_y + ROW_HEIGHT / 2, ICON_GRIP, 8.0, theme.muted);
        let icon_x = left + 30;
        match &listed.icon {
            Some(icon) => canvas::faded_image(icon_x, row_y + (ROW_HEIGHT - APP_ICON_SIZE) / 2, APP_ICON_SIZE, icon, icon_strength),
            None => canvas::round_rect(icon_x, row_y + (ROW_HEIGHT - APP_ICON_SIZE) / 2, APP_ICON_SIZE, APP_ICON_SIZE, CARD_RADIUS as f32, theme.button),
        }
        let text_x = icon_x + APP_ICON_SIZE + 10;
        let room = left + width - 14 - self.chooser_width() - NAME_GAP - text_x;
        let hint = if listed.is_running { listed.bundle_id.as_str() } else { "Not running now" };
        canvas::text(text_x, row_y + 7, &fitted(&listed.name, &self.fonts.body, room), &self.fonts.body, name_color, Align::Left);
        canvas::text(text_x, row_y + 27, &fitted(hint, &self.fonts.small, room), &self.fonts.small, theme.muted, Align::Left);
        let chosen = self.settings.section_of(&listed.bundle_id).number();
        let label = SECTION_OPTIONS[usize::from(chosen)];
        if self.row_drag.is_some() {
            // No drop-down clicks while a row is moving.
            let saved = self.hits.len();
            self.draw_chooser(left + width - 14, row_y, label, Action::ChooseSection(index));
            self.hits.truncate(saved);
        } else {
            self.draw_chooser(left + width - 14, row_y, label, Action::ChooseSection(index));
        }
    }

    /// Returns the Items row slot under a height, kept inside the list.
    fn row_slot_at(&self, y: i32) -> usize {
        let slot = ((y - self.list_top).max(0) / (ROW_HEIGHT + ROW_GAP)) as usize;
        slot.min(self.apps.len().saturating_sub(1))
    }

    /// Starts a possible row drag when a press lands on an Items row, away from its drop-down.
    fn press_at(&mut self, x: i32, y: i32) {
        self.row_press = None;
        if self.page != ITEMS_PAGE || self.is_confirming_reset || self.apps.len() < 2 || y < HEADER_HEIGHT {
            return;
        }
        let (left, width) = (content_left(), content_width());
        let bottom = self.list_top + self.apps.len() as i32 * (ROW_HEIGHT + ROW_GAP);
        let is_on_rows = x >= left && x < left + width && y >= self.list_top && y < bottom;
        let is_on_chooser = matches!(self.action_at(x, y), Some(Action::ChooseSection(_)));
        if is_on_rows && !is_on_chooser {
            self.row_press = Some((self.row_slot_at(y), y));
        }
    }

    /// Moves the pressed row with the pointer once it has moved far enough to count as a drag.
    fn drag_to(&mut self, y: i32) {
        let Some((from, start)) = self.row_press else {
            return;
        };
        let shift = y - start;
        if self.row_drag.is_none() && shift.abs() < DRAG_START {
            return;
        }
        self.row_drag = Some((from, self.row_slot_at(y), shift));
        self.hover = None;
        self.invalidate();
    }

    /// Drops a row in its new place and saves the order the Bar and the List follow.
    fn drop_row(&mut self, from: usize, to: usize) -> Effects {
        self.row_press = None;
        self.row_drag = None;
        self.invalidate();
        if from >= self.apps.len() || from == to {
            return Effects::default();
        }
        let moved = self.apps.remove(from);
        self.apps.insert(to.min(self.apps.len()), moved);
        self.settings.order = self.apps.iter().map(|listed| listed.bundle_id.clone()).collect();
        Effects { apply: Some(self.settings.clone()), ..Effects::default() }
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

    /// Returns how wide the section drop-down is: room for its longest choice and the arrows.
    fn chooser_width(&self) -> i32 {
        SECTION_OPTIONS.iter().map(|option| canvas::text_width(option, &self.fonts.body)).max().unwrap_or(0) + SEGMENT_PADDING * 3 + 14
    }

    /// Draws a drop-down showing the current choice, ending at `right`, on the segment track's colours.
    fn draw_chooser(&mut self, right: i32, y: i32, label: &str, action: Action) {
        let theme = self.theme;
        let (width, height, top) = (self.chooser_width(), 32, y + 9);
        let x = right - width;
        let fill = if self.is_hover(action) { theme.button_hover } else { theme.segment_track_on_card };
        canvas::round_rect(x, top, width, height, CARD_RADIUS as f32, fill);
        canvas::text(x + SEGMENT_PADDING + 2, top + 6, label, &self.fonts.body, theme.text, Align::Left);
        canvas::symbol(right - SEGMENT_PADDING - 5, top + height / 2, ICON_CHOOSER, 7.0, theme.muted);
        self.add_hit(x, top, width, height, action);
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
        let down = (value > min).then(|| value.saturating_sub(step).max(min));
        let up = (value < max).then(|| (value + step).min(max));
        self.draw_stepper_to(right, y, label, (down, up), is_enabled, action_for);
    }

    /// Draws a stepper whose minus and plus go to the given values; None greys that button out.
    fn draw_stepper_to(&mut self, right: i32, y: i32, label: &str, (down, up): (Option<u32>, Option<u32>), is_enabled: bool, action_for: fn(u32) -> Action) {
        let theme = self.theme;
        let (size, top) = (STEPPER_BUTTON, y + STEPPER_TOP);
        let value_width = STEPPER_VALUE_WIDTH;
        let plus_x = right - size;
        let minus_x = plus_x - value_width - size;
        let buttons = [(minus_x, ICON_MINUS, down), (plus_x, ICON_PLUS, up)];
        for (x, icon, new_value) in buttons {
            let is_active = is_enabled && new_value.is_some();
            let action = action_for(new_value.unwrap_or_default());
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

    /// Draws a reset row. Just after its reset, its hint turns into a green "done" line for a few seconds.
    fn draw_reset_row(&mut self, left: i32, y: i32, width: i32, (label, hint): (&str, &str), button: &str, action: Action) {
        let theme = self.theme;
        self.row_card(left, y, width, ROW_HEIGHT);
        let done_by = if action == Action::AskReset { Action::ConfirmReset } else { Action::ResetPage };
        let is_done = self.reset_done == Some(done_by);
        if is_done {
            canvas::text(left + 14, y + 7, label, &self.fonts.body, theme.text, Align::Left);
            canvas::symbol(left + 20, y + 27 + self.fonts.small.box_height / 2, ICON_DONE, 8.0, theme.good);
            canvas::text(left + 30, y + 27, "Done. Back to the defaults.", &self.fonts.small, theme.good, Align::Left);
        } else {
            self.row_label(left, y, label, hint);
        }
        let fill = if self.is_hover(action) { theme.button_hover } else { theme.button };
        self.draw_button(left + width - 14, y + (ROW_HEIGHT - BUTTON_HEIGHT) / 2, button, (fill, theme.text), action);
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
        let (title, detail, confirm) = if self.is_confirming_page { ("Reset settings only?", RESET_PAGE_DETAIL, Action::ResetPage) } else { ("Reset all settings?", RESET_DETAIL, Action::ConfirmReset) };
        canvas::text(text_x, tile_y + 1, title, &self.fonts.strong, theme.text, Align::Left);
        canvas::text(text_x, tile_y + 21, "This cannot be undone", &self.fonts.small, theme.muted, Align::Left);
        for (position, line) in detail.iter().enumerate() {
            canvas::text(x + 20, y + 76 + position as i32 * 20, line, &self.fonts.body, theme.text, Align::Left);
        }
        let button_y = y + CONFIRM_HEIGHT - 20 - BUTTON_HEIGHT;
        let right = x + CONFIRM_WIDTH - 20;
        let reset_fill = if self.is_hover(confirm) { mix(theme.danger, 0x000000, 0.12) } else { theme.danger };
        let reset_width = self.draw_button(right, button_y, "Reset", (reset_fill, 0xFFFFFF), confirm);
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
            Action::AskScreen => effects.opens_screen_access = true,
            Action::ChooseSection(index) => {
                let Some(hit) = self.hits.iter().find(|hit| hit.action == action).copied() else {
                    return effects;
                };
                effects.opens_section_menu = Some((index, hit.x, hit.y + hit.height));
            }
            Action::SetShowAs(choice) => {
                self.settings.show_as = ShowAs::from_number(choice);
                effects.apply = Some(self.settings.clone());
            }
            Action::SetWindowTheme(choice) => {
                self.settings.window_theme = choice.min(2);
                set_theme_choice(self.settings.window_theme);
                self.theme = current_theme();
                effects.apply = Some(self.settings.clone());
                effects.applies_theme = true;
            }
            Action::ToggleKeepOnTop => {
                self.settings.keeps_windows_on_top = !self.settings.keeps_windows_on_top;
                effects.window_level = Some(window_level(&self.settings));
                effects.apply = Some(self.settings.clone());
            }
            Action::SetUpdateCheck(choice) => {
                self.settings.update_check = UpdateCheck::from_number(choice);
                effects.apply = Some(self.settings.clone());
            }
            Action::CheckNow => effects.checks_updates = true,
            Action::ResetPage => {
                let fresh = Settings {
                    sections: self.settings.sections.clone(),
                    order: self.settings.order.clone(),
                    last_update_check: self.settings.last_update_check,
                    is_saved_to_disk: self.settings.is_saved_to_disk,
                    ..Settings::default()
                };
                self.settings = fresh.clone();
                set_theme_choice(fresh.window_theme);
                self.theme = current_theme();
                self.reset_done = Some(Action::ResetPage);
                self.is_confirming_reset = false;
                effects = Effects { apply: Some(fresh.clone()), starts_done_timer: true, applies_theme: true, window_level: Some(window_level(&fresh)), ..Effects::default() };
            }
            Action::SetIcon(choice) => {
                self.settings.icon_style = IconStyle::from_number(choice);
                effects.apply = Some(self.settings.clone());
            }
            Action::SetMenuFont(points) => {
                self.settings.menu_font_points = points.clamp(MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::SetBarSize(points) => {
                self.settings.bar_points = points.clamp(MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::SetListSize(points) => {
                self.settings.list_points = points.clamp(MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::EditWidth => {
                effects.edits_width = self.hits.iter().find(|hit| hit.action == action).map(|hit| (hit.x, hit.y, hit.width, hit.height));
            }
            Action::ToggleLargeScreens => {
                self.settings.shows_all_on_large_screens = !self.settings.shows_all_on_large_screens;
                effects.apply = Some(self.settings.clone());
            }
            Action::SetSmallWidth(points) => {
                self.settings.small_screen_points = points.clamp(SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX);
                effects.apply = Some(self.settings.clone());
            }
            Action::AskResetPage => {
                self.is_confirming_reset = true;
                self.is_confirming_page = true;
                self.reset_done = None;
            }
            Action::AskReset => {
                self.is_confirming_reset = true;
                self.is_confirming_page = false;
                self.reset_done = None;
            }
            Action::CancelReset => self.is_confirming_reset = false,
            Action::ConfirmReset => {
                let fresh = Settings { last_update_check: self.settings.last_update_check, is_saved_to_disk: self.settings.is_saved_to_disk, ..Settings::default() };
                self.settings = fresh.clone();
                set_theme_choice(fresh.window_theme);
                self.theme = current_theme();
                self.is_confirming_reset = false;
                self.reset_done = Some(Action::ConfirmReset);
                effects = Effects { apply: Some(fresh.clone()), starts_done_timer: true, applies_theme: true, window_level: Some(window_level(&fresh)), ..Effects::default() };
            }
        }
        self.hover = None;
        self.invalidate();
        effects
    }

    /// Moves the app on row `index` to a section.
    fn set_section(&mut self, index: usize, choice: u8) -> Effects {
        let Some(id) = self.apps.get(index).map(|listed| listed.bundle_id.clone()) else {
            return Effects::default();
        };
        self.settings.set_section(&id, Section::from_number(choice));
        self.invalidate();
        Effects { apply: Some(self.settings.clone()), ..Effects::default() }
    }

    /// Returns what is under the mouse. The newest areas sit on top, so they are checked first.
    fn action_at(&self, x: i32, y: i32) -> Option<Action> {
        self.hits.iter().rev().find(|hit| x >= hit.x && x < hit.x + hit.width && y >= hit.y && y < hit.y + hit.height).map(|hit| hit.action)
    }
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

/// Returns the main screen's width in points, so the small screen hint speaks about the user's own Mac.
fn main_screen_width() -> Option<u32> {
    objc2_app_kit::NSScreen::mainScreen(main_thread()).map(|screen| screen.frame().size.width.round() as u32)
}

fn window_level(settings: &Settings) -> isize {
    if settings.keeps_windows_on_top {
        WINDOW_LEVEL_FLOATING
    } else {
        WINDOW_LEVEL_NORMAL
    }
}

/// Opens the section drop-down under an app's row, as a native menu with the current choice ticked.
fn open_section_menu(index: usize, x: i32, bottom: i32) {
    let Some((view, chosen)) = with_window(|state| {
        let chosen = state.apps.get(index).map(|listed| state.settings.section_of(&listed.bundle_id).number()).unwrap_or(0);
        (state.view.clone(), chosen)
    }) else {
        return;
    };
    let menu = NSMenu::new(main_thread());
    let target = delegate();
    let target: &objc2::runtime::AnyObject = target.as_ref();
    for (choice, label) in SECTION_OPTIONS.iter().enumerate() {
        // SAFETY: the delegate answers sectionPicked: and lives for the whole app.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(main_thread()), &NSString::from_str(label), Some(sel!(sectionPicked:)), &NSString::new()) };
        // SAFETY: as above.
        unsafe { item.setTarget(Some(target)) };
        item.setTag((index * SECTION_OPTIONS.len() + choice) as isize);
        item.setState(if choice == usize::from(chosen) { NSControlStateValueOn } else { NSControlStateValueOff });
        menu.addItem(&item);
    }
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(f64::from(x), f64::from(bottom + 4)), Some(&view));
}

/// A choice in an app's section drop-down: the tag holds the row and the choice.
pub fn on_section_picked(tag: isize) {
    let Ok(tag) = usize::try_from(tag) else {
        return;
    };
    let count = SECTION_OPTIONS.len();
    if let Some(effects) = with_window(|state| state.set_section(tag / count, (tag % count) as u8)) {
        run_effects(effects);
    }
}

/// Redraws the window, for the update status.
pub fn refresh() {
    with_window(|state| state.invalidate());
}

/// Takes in settings changed outside the window (an order dragged in the Bar or List, an update check),
/// so the window never saves an older copy over them.
pub fn on_settings_changed(settings: Settings) {
    let Some(apps) = with_window(|state| {
        state.settings = settings.clone();
        state.apps.clone()
    }) else {
        return;
    };
    let mut apps = apps;
    let running: Vec<ListedApp> = apps.iter().filter(|listed| listed.is_running).cloned().collect();
    let mut sorted = running;
    sort_by_order(&mut sorted, &settings.order, |app| &app.bundle_id, |app| app.name.clone());
    sorted.extend(apps.drain(..).filter(|listed| !listed.is_running));
    with_window(|state| {
        state.apps = sorted;
        state.invalidate();
    });
}

/// Runs what a click asked for, with WINDOW unborrowed.
fn run_effects(effects: Effects) {
    if let Some(settings) = effects.apply {
        apply(settings);
    }
    if effects.opens_screen_access {
        crate::glyphs::ask_for_screen_access();
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(SCREEN_RECORDING_PANE)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
    if effects.opens_access {
        apps::ask_for_accessibility();
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_PANE)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
    if effects.applies_theme {
        apply_theme();
    }
    if let Some(level) = effects.window_level {
        if let Some(window) = with_window(|state| state.window.clone()) {
            window.setLevel(level);
        }
    }
    if effects.checks_updates {
        updater::check_now();
    }
    if let Some((index, x, bottom)) = effects.opens_section_menu {
        open_section_menu(index, x, bottom);
    }
    if let Some(area) = effects.edits_width {
        start_width_edit(area);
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

/// A press: remembers an Items row under it, which may become a drag.
pub fn on_mouse_down(x: i32, y: i32) {
    end_width_edit(false);
    with_window(|state| state.press_at(x, y));
}

/// The pointer moved with the button down: drags the pressed Items row.
pub fn on_mouse_drag(_x: i32, y: i32) {
    with_window(|state| state.drag_to(y));
}

/// The button came up: drops a dragged row, or else clicks what is under the pointer.
pub fn on_click(x: i32, y: i32) {
    let effects = with_window(|state| {
        state.row_press = None;
        match state.row_drag {
            Some((from, to, _)) => state.drop_row(from, to),
            None => state.handle_click(x, y),
        }
    });
    if let Some(effects) = effects {
        run_effects(effects);
    }
}

/// Scrolls the page by the distance the trackpad or wheel reports.
pub fn on_scroll(delta: i32) {
    end_width_edit(false);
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
    window.setLevel(window_level(&settings));
    let theme = current_theme();
    apply_title_bar(&window, &theme);
    let apps = listed_apps(&settings);
    let state = SettingsWindow {
        window: window.clone(),
        view,
        settings,
        apps,
        has_access: apps::has_accessibility(),
        has_screen_access: crate::glyphs::has_screen_access(),
        fonts: Fonts::new(),
        theme,
        page,
        scroll: 0,
        content_height: 0,
        hits: Vec::new(),
        hover: None,
        is_confirming_reset: false,
        list_top: 0,
        row_press: None,
        row_drag: None,
        is_confirming_page: false,
        reset_done: None,
        done_timer: None,
        width_field: None,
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
/// Puts a box over the width's value, holding the width selected, so a new one can be typed.
fn start_width_edit((left, top, width, height): (i32, i32, i32, i32)) {
    end_width_edit(false);
    let Some((window, view, points, font, theme)) = with_window(|state| (state.window.clone(), state.view.clone(), state.settings.small_screen_points, state.fonts.body.ns_font().retain(), state.theme)) else {
        return;
    };
    let field = NSTextField::textFieldWithString(&NSString::from_str(&points.to_string()), main_thread());
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(true);
    field.setBackgroundColor(Some(&canvas::color(theme.button)));
    field.setTextColor(Some(&canvas::color(theme.text)));
    field.setFocusRingType(NSFocusRingType::None);
    field.setFont(Some(&font));
    field.setAlignment(NSTextAlignment::Center);
    if let Some(cell) = field.cell() {
        cell.setUsesSingleLineMode(true);
        cell.setScrollable(true);
        cell.setSendsActionOnEndEditing(false);
    }
    // The value's text is one line high, centred in the box like the drawn value.
    let line = field.intrinsicContentSize().height.ceil() as i32;
    field.setFrame(NSRect::new(NSPoint::new(f64::from(left), f64::from(top + (height - line) / 2)), NSSize::new(f64::from(width), f64::from(line))));
    let target = delegate();
    let target: &AnyObject = target.as_ref();
    // SAFETY: the delegate lives for the whole app and answers Return and Escape for the box.
    unsafe {
        let _: () = objc2::msg_send![&*field, setDelegate: target];
    }
    view.addSubview(&field);
    window.makeFirstResponder(Some(&field));
    // SAFETY: a nil sender is allowed; the box is in the window, so it can take the selection.
    unsafe { field.selectText(None) };
    with_window(|state| state.width_field = Some(field));
}

/// Closes the width box. With `saves`, its number becomes the width, kept inside the allowed range;
/// a box holding no number changes nothing.
fn end_width_edit(saves: bool) {
    let Some(field) = with_window(|state| state.width_field.take()).flatten() else {
        return;
    };
    let typed: String = field.stringValue().to_string().chars().filter(char::is_ascii_digit).collect();
    field.removeFromSuperview();
    let Some(window) = with_window(|state| state.window.clone()) else {
        return;
    };
    window.makeFirstResponder(None);
    if let (true, Ok(points)) = (saves, typed.parse::<u32>()) {
        let changed = with_window(|state| {
            state.settings.small_screen_points = points.clamp(SMALL_SCREEN_POINTS_MIN, SMALL_SCREEN_POINTS_MAX);
            state.settings.clone()
        });
        if let Some(settings) = changed {
            run_effects(Effects { apply: Some(settings), ..Effects::default() });
        }
    }
    with_window(|state| state.invalidate());
}

/// Return or Escape in the width box: Return saves the typed width, Escape keeps the old one. Returns
/// true when the key was handled here.
pub fn on_width_key(is_return: bool) -> bool {
    if with_window(|state| state.width_field.is_some()) != Some(true) {
        return false;
    }
    end_width_edit(is_return);
    true
}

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
        state.reset_done = None;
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
    let has_screen_access = crate::glyphs::has_screen_access();
    with_window(|state| {
        state.apps = listed;
        state.has_access = has_access;
        state.has_screen_access = has_screen_access;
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

/// Raises the reset confirm card, for "Reset all" or for "Settings only", for checks.
pub fn ask_reset_for_checks(is_page: bool) {
    with_window(|state| {
        state.is_confirming_reset = true;
        state.is_confirming_page = is_page;
    });
}

/// Drags the app on Items row `from` to row `to`, as the mouse does, for checks.
pub fn drag_for_checks(from: usize, to: usize) {
    if with_window(|_| ()).is_none() {
        let Some(settings) = app::settings() else {
            return;
        };
        build(settings, ITEMS_PAGE);
    }
    if let Some(effects) = with_window(|state| state.drop_row(from, to)) {
        run_effects(effects);
    }
}
