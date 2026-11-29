//! The app's state: the Mini Bar icon, the app opened from the Bar or List, and the settings. Every
//! change to either ends in `sync_hide`, which turns them into one order for the helper.
//!
//! The tucked away apps stay hidden the whole time: on a small screen macOS 27 folds icons away again
//! when too many are out, so they are never all put back. A click opens the Bar or the List instead;
//! picking an app there lets just that app back for a moment and presses its icon, so its menu opens.

use crate::apps::{has_open_menu, installed_app_ids, press_menu_bar_item, right_click_menu_bar_item, running_apps_among, running_ids, running_ui_ids, OWN_ID};
use crate::delegate::{current_event_asks_for_menu, current_event_has_option, delegate, main_thread, start_timer, watch_system_events};
use crate::hider::Hider;
use crate::reveal_ui::{self, PanelItem};
use crate::{glyphs, menu_ui, sensors, settings_ui, status_icon, theme, updater};
use minibar_shared::rules::{allow_list, apps_to_hide, is_large_screen, is_system_owned, is_small_screen, rehide_after, sort_by_order, PanelScope};
use minibar_shared::icon::IconStyle;
use minibar_shared::settings::{Settings, ShowAs};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::sel;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent, NSMenu, NSScreen, NSStatusItem};
use objc2_foundation::{NSRect, NSTimer};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const HOVER_DELAY_SECONDS: f64 = 0.45;
/// When the re-hide time comes while the pointer is on the menu bar (say, in the opened app's menu), it
/// waits this much longer instead of pulling the icon away from under the pointer.
const REHIDE_RETRY_SECONDS: f64 = 3.0;
/// The menu bar's height, measured from the top of its screen, for "is the pointer on the bar".
const MENU_BAR_REACH: f64 = 40.0;
/// How long macOS takes to draw an icon it has just let back, before it can be pressed (Icey waits 0.4
/// to 0.6 s). One more try follows if the first press finds nothing.
const PRESS_DELAY_SECONDS: f64 = 0.6;
const PRESS_TRIES: u8 = 2;

/// What the Mini Bar menu holds when it next opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MenuKind {
    /// Settings and Quit, from a right click.
    Settings,
    /// The Bar or the List, from a left click.
    Panel(PanelScope),
    /// A note that every app is already on the bar, from a left click when nothing is tucked away.
    AllShown,
}

struct App {
    status_item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    settings: Settings,
    /// What the next opening holds when it is not a click's to decide (hover, check mode).
    forced_kind: Option<MenuKind>,
    is_panel_open: bool,
    /// True from the click that opens a menu until that menu closes.
    is_menu_open: bool,
    /// The app picked in the Bar or List, opened once the panel has closed.
    pending_pick: Option<(String, bool)>,
    /// The opened app was picked with a right click, so its right-click menu is opened.
    opened_by_right: bool,
    /// The app let back on the bar for its menu, if any.
    opened: Option<String>,
    press_tries_left: u8,
    hider: Hider,
    /// Every app the hide may allow: the installed ones and every app seen running. It only grows, so
    /// apps starting and quitting leave the hide as it is.
    known: BTreeSet<String>,
    /// Waits a moment after an app starts or quits, so a burst of them makes one update.
    apps_timer: Option<Retained<NSTimer>>,
    /// True while a camera or microphone is in use, when no hide may be on (see `sensors.rs`).
    is_capturing: bool,
    /// Checks every few seconds, only while a camera or microphone is in use, for when both stop.
    capture_timer: Option<Retained<NSTimer>>,
    rehide_timer: Option<Retained<NSTimer>>,
    hover_timer: Option<Retained<NSTimer>>,
    /// The style and open state the icon was last drawn with.
    drawn_icon: Option<(IconStyle, bool)>,
    /// Steps left in check mode (MINIBAR_CHECK), oldest first.
    check_steps: Vec<CheckStep>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<T>(action: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut state| state.as_mut().map(action)))
}

/// Starts the app and runs until Quit.
pub fn run() {
    let application = NSApplication::sharedApplication(main_thread());
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let app_delegate = delegate();
    application.setDelegate(Some(ProtocolObject::from_ref(&*app_delegate)));
    application.run();
}

/// Creates the menu bar item once launching has finished and tucks the chosen icons away.
pub fn finish_startup() {
    crate::startup::refresh_path();
    let settings = Settings::load();
    theme::set_theme_choice(settings.window_theme);
    let status_item = status_icon::create_status_icon(settings.icon_style);
    status_icon::watch_clicks_and_hover(&status_item);
    let menu = NSMenu::new(main_thread());
    menu.setDelegate(Some(ProtocolObject::from_ref(&*delegate())));
    // The menu stays on the item, as Juice Bar's does, so every click opens it natively; what it holds is
    // decided as it opens.
    status_item.setMenu(Some(&menu));
    let check_steps = check_steps_from_env();
    APP.with(|cell| {
        *cell.borrow_mut() = Some(App {
            status_item,
            menu,
            settings,
            forced_kind: None,
            is_panel_open: false,
            is_menu_open: false,
            pending_pick: None,
            opened_by_right: false,
            opened: None,
            press_tries_left: 0,
            hider: Hider::default(),
            known: installed_app_ids(),
            apps_timer: None,
            is_capturing: false,
            capture_timer: None,
            rehide_timer: None,
            hover_timer: None,
            drawn_icon: None,
            check_steps,
        });
    });
    // The icons are all still out at launch: their glyphs are captured before the hide starts.
    let tucked = with_app(|app| tucked_ids(&app.settings)).unwrap_or_default();
    glyphs::capture_then(&tucked, &BTreeSet::new(), Box::new(|| {
        with_app(sync_hide);
    }));
    watch_system_events();
    sensors::watch(on_capture_changed);
    on_capture_changed();
    start_check_if_asked();
    updater::on_launch();
}

/// Returns the running apps set to Show on click or Never show.
fn tucked_ids(settings: &Settings) -> Vec<String> {
    let running = running_ids();
    settings.sections.keys().filter(|id| running.contains(*id)).cloned().collect()
}

/// Sends the helper the hide for the current state and redraws the icon. Runs after every change.
fn sync_hide(app: &mut App) {
    let to_hide = hidden_now(app);
    let running = running_ui_ids();
    app.known.extend(running.iter().cloned());
    app.hider.apply(allow_list(&running, &app.known, &to_hide, OWN_ID, app.is_capturing));
    refresh_icon(app);
}

fn refresh_icon(app: &mut App) {
    let is_open = app.is_panel_open || app.opened.is_some();
    // Most changes (an app starting or quitting, a menu opening) leave the icon as it is, so it is only
    // drawn again when it really changes.
    if app.drawn_icon == Some((app.settings.icon_style, is_open)) {
        return;
    }
    app.drawn_icon = Some((app.settings.icon_style, is_open));
    status_icon::update_status_icon(&app.status_item, app.settings.icon_style, is_open, app.settings.sections.is_empty());
}

/// Ends the hide before quitting, so every icon is back at once.
pub fn on_quit() {
    APP.with(|cell| cell.borrow_mut().take());
}

fn cancel_timer(timer: &mut Option<Retained<NSTimer>>) {
    if let Some(timer) = timer.take() {
        timer.invalidate();
    }
}

/// Tucks the opened app away again.
fn close_opened(app: &mut App) {
    cancel_timer(&mut app.rehide_timer);
    app.press_tries_left = 0;
    if app.opened.take().is_some() {
        sync_hide(app);
    }
}

/// Lets one tucked away app back on the bar, then presses its icon once macOS has drawn it.
fn open_app(app: &mut App, bundle_id: String, is_right: bool) {
    app.opened_by_right = is_right;
    cancel_timer(&mut app.rehide_timer);
    app.opened = Some(bundle_id);
    app.press_tries_left = PRESS_TRIES;
    sync_hide(app);
    start_timer(PRESS_DELAY_SECONDS, sel!(pressOpened:), false);
    if let Some(seconds) = rehide_after(&app.settings, is_on_small_screen(app)) {
        app.rehide_timer = Some(start_timer(f64::from(seconds), sel!(rehide:), false));
    }
}

/// Captures the opened app's icon while it is on the bar (so its glyph is fresh), then presses it.
pub fn on_press_opened() {
    let Some(Some((id, hidden))) = with_app(|app| app.opened.clone().filter(|_| app.press_tries_left > 0).map(|id| (id, hidden_now(app)))) else {
        return;
    };
    let ids = [id.clone()];
    glyphs::capture_then(&ids, &hidden, Box::new(move || press_opened(&id)));
}

/// Presses the opened app's icon, trying once more a moment later if macOS has not drawn it yet.
fn press_opened(id: &str) {
    if with_app(|app| app.opened.as_deref() == Some(id) && app.press_tries_left > 0) != Some(true) {
        return;
    }
    let is_right = with_app(|app| app.opened_by_right).unwrap_or(false);
    let pressed = if is_right { right_click_menu_bar_item(id) } else { press_menu_bar_item(id) };
    with_app(|app| {
        app.press_tries_left = app.press_tries_left.saturating_sub(1);
        if !pressed && app.press_tries_left > 0 {
            start_timer(PRESS_DELAY_SECONDS, sel!(pressOpened:), false);
        } else {
            app.press_tries_left = 0;
        }
    });
    if is_check_mode() {
        eprintln!("check: pressed {id}: {pressed}");
    }
}

/// Returns the width of the screen holding the menu bar item, or the main screen's.
fn screen_width(app: &App) -> Option<f64> {
    let screen = app.status_item.button(main_thread()).and_then(|button| button.window()).and_then(|window| window.screen());
    let screen = screen.or_else(|| NSScreen::mainScreen(main_thread()))?;
    Some(screen.frame().size.width)
}

fn is_on_small_screen(app: &App) -> bool {
    screen_width(app).is_some_and(|width| is_small_screen(width, &app.settings))
}

fn is_on_large_screen(app: &App) -> bool {
    screen_width(app).is_some_and(|width| is_large_screen(width, &app.settings))
}

/// Returns true when "Show all icons on large screens" is on and this screen is large, so the Show on
/// click apps are already on the bar and a left click has nothing to reveal.
fn shows_every_app(app: &App) -> bool {
    app.settings.shows_all_on_large_screens && is_on_large_screen(app)
}

/// Returns the apps to keep off the bar right now, for this screen and the app opened from the panel.
fn hidden_now(app: &App) -> BTreeSet<String> {
    apps_to_hide(&app.settings, app.opened.as_deref(), is_on_large_screen(app))
}

/// Opens the Bar or List without a click (hover, check mode), unless nothing is set to hide.
fn open_panel(scope: PanelScope) {
    if with_app(|app| !app.settings.sections.is_empty() && !shows_every_app(app)) == Some(true) {
        open_menu(MenuKind::Panel(scope));
    }
}

/// Opens the item's menu as `kind` without a click on it.
fn open_menu(kind: MenuKind) {
    let Some(item) = with_app(|app| {
        app.forced_kind = Some(kind);
        app.status_item.clone()
    }) else {
        return;
    };
    if let Some(button) = item.button(main_thread()) {
        // SAFETY: a nil sender is allowed, and the button stays alive through the call.
        unsafe { button.performClick(None) };
    }
}

/// Fills the menu just before it opens. A right or Control click gets Settings and Quit, the one way to
/// Settings; a click gets the Bar or List of the Show on click apps, and an Option-click the Never show
/// ones too. With nothing set to hide, a click leaves the menu empty, and an empty menu does not open.
pub fn on_menu_opening(menu: &NSMenu) {
    let Some((kind, settings)) = with_app(|app| {
        cancel_timer(&mut app.hover_timer);
        let kind = app.forced_kind.take().unwrap_or_else(|| {
            if current_event_asks_for_menu() {
                MenuKind::Settings
            } else if current_event_has_option() {
                MenuKind::Panel(PanelScope::All)
            } else if shows_every_app(app) {
                MenuKind::AllShown
            } else {
                MenuKind::Panel(PanelScope::OnClick)
            }
        });
        if matches!(kind, MenuKind::Panel(_)) {
            close_opened(app);
        }
        (kind, app.settings.clone())
    }) else {
        return;
    };
    if is_check_mode() {
        eprintln!("check: menu opening as {kind:?}");
    }
    let is_panel = matches!(kind, MenuKind::Panel(_));
    match kind {
        MenuKind::Settings => menu_ui::show_menu(menu, settings.menu_font_points),
        MenuKind::AllShown => menu_ui::show_all_shown_note(menu, settings.menu_font_points),
        MenuKind::Panel(_) if settings.sections.is_empty() => {
            menu.removeAllItems();
            return;
        }
        MenuKind::Panel(scope) => {
            let ids: Vec<String> = settings.sections.iter().filter(|(id, section)| scope.includes(**section) && !is_system_owned(id)).map(|(id, _)| id.clone()).collect();
            let mut items: Vec<PanelItem> = running_apps_among(&ids).into_iter().map(|app| PanelItem { glyph: glyphs::glyph_for(&app.bundle_id), bundle_id: app.bundle_id, name: app.name, icon: app.icon }).collect();
            sort_by_order(&mut items, &settings.order, |item| &item.bundle_id, |item| item.name.clone());
            let is_list = settings.show_as == ShowAs::List;
            let points = if is_list { settings.list_points } else { settings.bar_points };
            reveal_ui::show_panel(menu, items, is_list, points);
        }
    }
    with_app(|app| {
        app.pending_pick = None;
        app.is_menu_open = true;
        app.is_panel_open = is_panel;
        refresh_icon(app);
    });
}

/// The menu closed, by a pick, Escape or a click outside: opens the picked app, if any.
pub fn on_menu_closed() {
    if is_check_mode() {
        eprintln!("check: menu closed");
    }
    with_app(|app| {
        app.is_menu_open = false;
        app.is_panel_open = false;
        match app.pending_pick.take() {
            Some((id, is_right)) => open_app(app, id, is_right),
            None => refresh_icon(app),
        }
    });
}

/// Remembers the app picked in the Bar or List; it opens once the menu has closed.
pub fn on_panel_pick(bundle_id: String, is_right: bool) {
    with_app(|app| app.pending_pick = Some((bundle_id, is_right)));
}

/// Checks whether the pointer is on a menu bar, where the opened app's menu may be open.
fn is_pointer_on_menu_bar() -> bool {
    let point = NSEvent::mouseLocation();
    NSScreen::screens(main_thread()).iter().any(|screen| {
        let frame = screen.frame();
        let top = frame.origin.y + frame.size.height;
        point.x >= frame.origin.x && point.x <= frame.origin.x + frame.size.width && point.y <= top && point.y >= top - MENU_BAR_REACH
    })
}

/// Tucks the opened app away when the re-hide time comes, unless the pointer is still on the bar or the
/// app's menu is still open.
pub fn on_rehide_timer() {
    with_app(|app| {
        app.rehide_timer = None;
        let is_in_use = is_pointer_on_menu_bar() || app.opened.as_deref().is_some_and(has_open_menu);
        if is_in_use {
            app.rehide_timer = Some(start_timer(REHIDE_RETRY_SECONDS, sel!(rehide:), false));
        } else {
            close_opened(app);
        }
    });
}

/// Starts waiting to see whether the pointer rests on the icon, when "Show on hover" is on.
pub fn on_icon_enter() {
    with_app(|app| {
        cancel_timer(&mut app.hover_timer);
        if app.settings.shows_on_hover && !app.is_panel_open && app.opened.is_none() && !app.settings.sections.is_empty() {
            app.hover_timer = Some(start_timer(HOVER_DELAY_SECONDS, sel!(hoverFired:), false));
        }
    });
}

pub fn on_icon_exit() {
    with_app(|app| cancel_timer(&mut app.hover_timer));
}

/// Opens the Bar or List once the pointer has rested on the icon.
pub fn on_hover_fired() {
    let is_idle = with_app(|app| {
        app.hover_timer = None;
        !app.is_panel_open && app.opened.is_none()
    });
    if is_idle == Some(true) {
        open_panel(PanelScope::OnClick);
    }
}

/// A display came or went, or changed size: on a small screen, tuck the opened app away at once, and
/// apply the hide for the new width, which can move the Show on click apps on or off the bar.
pub fn on_screens_changed() {
    with_app(|app| {
        if app.opened.is_some() && is_on_small_screen(app) {
            close_opened(app);
        }
        sync_hide(app);
    });
}

/// Debounce for app starts and quits.
const APPS_SETTLE_SECONDS: f64 = 0.3;

/// An app started or quit. A new app the hide does not know yet must be allowed, or its icon would be
/// hidden; a burst of changes is handled once, a moment later.
pub fn on_apps_changed() {
    with_app(|app| {
        cancel_timer(&mut app.apps_timer);
        app.apps_timer = Some(start_timer(APPS_SETTLE_SECONDS, sel!(appsSettled:), false));
    });
}

/// The apps have settled: updates the hide (sent only if it really changed) and the Items page.
pub fn on_apps_settled() {
    with_app(|app| {
        app.apps_timer = None;
        sync_hide(app);
    });
    settings_ui::on_apps_changed();
}

/// How often the camera and microphone are checked again while one is in use. The hide comes back on
/// the first check that finds both off, so a short pause in a call does not shuffle the bar twice, and
/// a stop whose notice never came is still seen. Nothing is checked while neither is in use.
const CAPTURE_CHECK_SECONDS: f64 = 2.0;

/// A camera or microphone started or stopped. Starting ends the hide at once, so macOS's in use
/// indicator shows the moment it appears; the hide comes back once a later check finds both off.
pub fn on_capture_changed() {
    if !sensors::is_capture_in_use() {
        return;
    }
    with_app(|app| {
        if !app.is_capturing {
            app.is_capturing = true;
            sync_hide(app);
        }
        if app.capture_timer.is_none() {
            app.capture_timer = Some(start_timer(CAPTURE_CHECK_SECONDS, sel!(captureCheck:), true));
        }
    });
}

/// Checks again while a camera or microphone was in use; once both are off the hide comes back.
pub fn on_capture_check() {
    if sensors::is_capture_in_use() {
        return;
    }
    with_app(|app| {
        cancel_timer(&mut app.capture_timer);
        app.is_capturing = false;
        sync_hide(app);
    });
}

/// Returns the menu bar item's frame and its screen's usable area, which the menu is placed against.
pub fn item_and_screen_frames() -> Option<(NSRect, NSRect)> {
    with_app(|app| {
        let window = app.status_item.button(main_thread()).and_then(|button| button.window())?;
        let area = window.screen()?.visibleFrame();
        Some((window.frame(), area))
    })
    .flatten()
}

/// Returns a copy of the settings, for the settings window.
pub fn settings() -> Option<Settings> {
    with_app(|app| app.settings.clone())
}

/// Saves new settings and applies them. Returns false when the app state was busy, so nothing was applied.
pub fn apply_settings(settings: Settings) -> bool {
    let change = with_app(|app| {
        settings.save();
        theme::set_theme_choice(settings.window_theme);
        let before = tucked_ids(&app.settings);
        let hidden_now = hidden_now(app);
        app.settings = settings;
        (tucked_ids(&app.settings).into_iter().filter(|id| !before.contains(id)).collect::<Vec<_>>(), hidden_now)
    });
    let Some((newly_tucked, hidden_now)) = change else {
        return false;
    };
    // An app being tucked away is still on the bar: its glyph is captured before it goes.
    glyphs::capture_then(&newly_tucked, &hidden_now, Box::new(|| {
        with_app(sync_hide);
    }));
    true
}

/// One step of check mode.
#[derive(Clone, Debug)]
enum CheckStep {
    /// Opens the Bar or List as a click does; the next steps run while it is open.
    Click,
    OptionClick,
    /// Paints the open Bar or List to MINIBAR_CHECK_DIR/panel_N.png.
    Capture(usize),
    /// Picks the app in a slot of the open Bar or List.
    Pick(usize),
    /// Drags the app on Items row A to row B, as the mouse does.
    Drag(usize, usize),
    /// Opens an app as a pick in the Bar or List does, without the menu: lets it back and presses it.
    Open(String),
    /// Closes the open menu.
    Close,
    Settings(usize),
    /// Raises the reset confirm card on the next settings capture: 0 for Reset all, 1 for Settings only.
    Confirm(usize),
    /// Prints the update state.
    Update,
    Quit,
}

/// Check mode, for testing without the mouse (debug builds only): MINIBAR_CHECK is a comma list of
/// steps run two seconds apart, each printed to stderr: "click", "option" (an Option-click),
/// "capture:N", "pick:N", "drag:A:B" (Items rows), "close", "open:<bundle id>", "settings:N" (paints
/// settings page N to MINIBAR_CHECK_DIR/settings_N_dark.png and _light.png), "update" and "quit".
fn check_steps_from_env() -> Vec<CheckStep> {
    let Some(text) = test_switch("MINIBAR_CHECK") else {
        return Vec::new();
    };
    let number = |value: &str| value.parse::<usize>().ok();
    text.split(',')
        .filter_map(|step| {
            let parts: Vec<&str> = step.trim().split(':').collect();
            match parts.as_slice() {
                ["click"] => Some(CheckStep::Click),
                ["option"] => Some(CheckStep::OptionClick),
                ["close"] => Some(CheckStep::Close),
                ["update"] => Some(CheckStep::Update),
                ["quit"] => Some(CheckStep::Quit),
                ["capture", slot] => number(slot).map(CheckStep::Capture),
                ["pick", slot] => number(slot).map(CheckStep::Pick),
                ["drag", from, to] => Some(CheckStep::Drag(number(from)?, number(to)?)),
                ["settings", page] => number(page).map(CheckStep::Settings),
                ["confirm", kind] => number(kind).map(CheckStep::Confirm),
                ["open", id] => Some(CheckStep::Open((*id).to_string())),
                _ => None,
            }
        })
        .collect()
}

const CHECK_STEP_SECONDS: f64 = 2.0;

fn start_check_if_asked() {
    if with_app(|app| !app.check_steps.is_empty()) == Some(true) {
        start_timer(CHECK_STEP_SECONDS, sel!(checkStep:), true);
    }
}

/// Reads a test-only switch from the environment. Only debug builds read them, so nothing can drive a
/// release build or make it write files.
#[cfg(debug_assertions)]
pub fn test_switch(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(not(debug_assertions))]
pub fn test_switch(_name: &str) -> Option<String> {
    None
}

/// Returns true in check mode (MINIBAR_CHECK, debug builds only).
pub fn is_check_mode() -> bool {
    test_switch("MINIBAR_CHECK").is_some()
}

/// Where check mode writes its pictures: MINIBAR_CHECK_DIR, or a folder only this user can open in the
/// user's cache folder.
fn check_folder() -> String {
    if let Some(folder) = test_switch("MINIBAR_CHECK_DIR") {
        return folder;
    }
    let folder = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join("Library/Caches/MiniBar/check");
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder);
    let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    folder.to_string_lossy().into_owned()
}

pub fn on_check_step() {
    let Some(step) = with_app(|app| (!app.check_steps.is_empty()).then(|| app.check_steps.remove(0))).flatten() else {
        NSApplication::sharedApplication(main_thread()).terminate(None);
        return;
    };
    eprintln!("check: {step:?}");
    let menu = with_app(|app| app.menu.clone());
    match step {
        CheckStep::Click => open_panel(PanelScope::OnClick),
        CheckStep::OptionClick => open_panel(PanelScope::All),
        CheckStep::Capture(number) => {
            let saved = menu.as_ref().is_some_and(|menu| reveal_ui::capture_open_panel(menu, &format!("{}/panel_{number}.png", check_folder())));
            eprintln!("check: panel saved {saved}, shows {:?}", menu.map(|menu| reveal_ui::shown_ids_for_checks(&menu)).unwrap_or_default());
        }
        CheckStep::Pick(slot) => {
            let picked = menu.is_some_and(|menu| reveal_ui::pick_for_checks(&menu, slot));
            eprintln!("check: picked slot {slot}: {picked}");
            // A menu opened from a timer closes at once, so its close notice has passed; run it again.
            if with_app(|app| app.is_menu_open) == Some(false) {
                on_menu_closed();
            }
        }
        CheckStep::Drag(from, to) => {
            settings_ui::drag_for_checks(from, to);
            eprintln!("check: dragged row {from} to {to}, order now {:?}", with_app(|app| app.settings.order.clone()).unwrap_or_default());
        }
        CheckStep::Open(id) => {
            with_app(|app| open_app(app, id, false));
        }
        CheckStep::Close => {
            if let Some(menu) = menu {
                menu.cancelTracking();
            }
        }
        CheckStep::Settings(page) => {
            let saved = settings_ui::capture_page_for_checks(page, &format!("{}/settings_{page}", check_folder()));
            eprintln!("check: settings page {page} saved {saved}");
        }
        CheckStep::Confirm(kind) => settings_ui::ask_reset_for_checks(kind == 1),
        CheckStep::Update => eprintln!("check: update {}", updater::status_text()),
        CheckStep::Quit => NSApplication::sharedApplication(main_thread()).terminate(None),
    }
    with_app(|app| eprintln!("check: opened {:?}, panel open {}", app.opened, app.is_panel_open));
}
