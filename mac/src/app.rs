//! The app's state: the Mini Bar icon, what is out on the bar, and the settings. Every change to
//! either ends in `sync_hide`, which turns them into one order for the helper.

use crate::apps::{running_ids, OWN_ID};
use crate::delegate::{current_event_asks_for_menu, current_event_has_option, delegate, main_thread, start_timer, watch_system_events};
use crate::hider::Hider;
use crate::{menu_ui, settings_ui, status_icon};
use minibar_shared::rules::{after_click, allow_list, apps_to_hide, is_small_screen, rehide_after, Reveal};
use minibar_shared::settings::Settings;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::sel;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent, NSMenu, NSScreen, NSStatusItem};
use objc2_foundation::{NSRect, NSTimer};
use std::cell::RefCell;

const HOVER_DELAY_SECONDS: f64 = 0.45;
/// When the re-hide time comes while the pointer is on the menu bar (say, in a shown app's menu), it
/// waits this much longer instead of pulling the icon away from under the pointer.
const REHIDE_RETRY_SECONDS: f64 = 3.0;
/// The menu bar's height, measured from the top of its screen, for "is the pointer on the bar".
const MENU_BAR_REACH: f64 = 40.0;

struct App {
    status_item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    settings: Settings,
    reveal: Reveal,
    hider: Hider,
    rehide_timer: Option<Retained<NSTimer>>,
    hover_timer: Option<Retained<NSTimer>>,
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
    let status_item = status_icon::create_status_icon(settings.icon_style);
    status_icon::watch_clicks_and_hover(&status_item);
    let menu = NSMenu::new(main_thread());
    menu.setDelegate(Some(ProtocolObject::from_ref(&*delegate())));
    let check_steps = check_steps_from_env();
    APP.with(|cell| {
        *cell.borrow_mut() = Some(App { status_item, menu, settings, reveal: Reveal::Tucked, hider: Hider::default(), rehide_timer: None, hover_timer: None, check_steps });
    });
    with_app(sync_hide);
    watch_system_events();
    start_check_if_asked();
}

/// Sends the helper the hide for the current state and redraws the icon. Runs after every change.
fn sync_hide(app: &mut App) {
    let to_hide = apps_to_hide(&app.settings, app.reveal);
    app.hider.apply(allow_list(&running_ids(), &to_hide, OWN_ID));
    let is_open = app.reveal != Reveal::Tucked;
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

/// Moves to a state, and starts the re-hide wait when something is out.
fn set_reveal(app: &mut App, reveal: Reveal) {
    app.reveal = reveal;
    cancel_timer(&mut app.rehide_timer);
    if reveal != Reveal::Tucked {
        if let Some(seconds) = rehide_after(&app.settings, is_on_small_screen(app)) {
            app.rehide_timer = Some(start_timer(f64::from(seconds), sel!(rehide:), false));
        }
    }
    sync_hide(app);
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

/// A left click only shows or tucks away the Show on click apps (Never show ones too with Option); with
/// nothing tucked away it does nothing. A right or Control click opens Settings and Quit, the one way to
/// Settings. The button sends its action on mouse up only, so opening the menu from here is safe.
pub fn on_icon_clicked() {
    with_app(|app| cancel_timer(&mut app.hover_timer));
    if current_event_asks_for_menu() {
        open_item_menu();
        return;
    }
    let is_option = current_event_has_option();
    with_app(|app| {
        if !app.settings.sections.is_empty() {
            let next = after_click(app.reveal, is_option);
            set_reveal(app, next);
        }
    });
}

/// Opens the menu from the item for a right click (mouse up), as Juice Bar and NetSpeedGauge do.
pub fn open_item_menu() {
    let Some((item, menu)) = with_app(|app| (app.status_item.clone(), app.menu.clone())) else {
        return;
    };
    let Some(button) = item.button(main_thread()) else {
        return;
    };
    item.setMenu(Some(&menu));
    // SAFETY: a nil sender is allowed, and the button stays alive through the call.
    unsafe { button.performClick(None) };
    item.setMenu(None);
}

/// Fills the right-click menu just before it opens.
pub fn on_menu_opening(menu: &NSMenu) {
    let points = with_app(|app| app.settings.menu_font_points).unwrap_or(minibar_shared::settings::MENU_FONT_POINTS_DEFAULT);
    menu_ui::show_menu(menu, points);
}

/// Checks whether the pointer is on a menu bar, where a shown app's menu may be open.
fn is_pointer_on_menu_bar() -> bool {
    let point = NSEvent::mouseLocation();
    NSScreen::screens(main_thread()).iter().any(|screen| {
        let frame = screen.frame();
        let top = frame.origin.y + frame.size.height;
        point.x >= frame.origin.x && point.x <= frame.origin.x + frame.size.width && point.y <= top && point.y >= top - MENU_BAR_REACH
    })
}

/// Tucks icons away when the re-hide time comes, unless the pointer is still on the bar.
pub fn on_rehide_timer() {
    with_app(|app| {
        app.rehide_timer = None;
        if is_pointer_on_menu_bar() {
            app.rehide_timer = Some(start_timer(REHIDE_RETRY_SECONDS, sel!(rehide:), false));
        } else {
            set_reveal(app, Reveal::Tucked);
        }
    });
}

/// Starts waiting to see whether the pointer rests on the icon, when "Show on hover" is on.
pub fn on_icon_enter() {
    with_app(|app| {
        cancel_timer(&mut app.hover_timer);
        if app.settings.shows_on_hover && app.reveal == Reveal::Tucked && !app.settings.sections.is_empty() {
            app.hover_timer = Some(start_timer(HOVER_DELAY_SECONDS, sel!(hoverFired:), false));
        }
    });
}

pub fn on_icon_exit() {
    with_app(|app| cancel_timer(&mut app.hover_timer));
}

/// Shows the Hidden apps once the pointer has rested on the icon.
pub fn on_hover_fired() {
    with_app(|app| {
        app.hover_timer = None;
        if app.reveal == Reveal::Tucked {
            set_reveal(app, Reveal::HiddenOut);
        }
    });
}

/// A display came or went, or changed size: on a small screen, tuck everything away at once.
pub fn on_screens_changed() {
    with_app(|app| {
        if app.reveal != Reveal::Tucked && is_on_small_screen(app) {
            set_reveal(app, Reveal::Tucked);
        }
    });
}

/// An app started or quit: the allow list must follow, or a newly started shown app would be hidden.
pub fn on_apps_changed() {
    with_app(sync_hide);
    settings_ui::on_apps_changed();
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
    with_app(|app| {
        settings.save();
        app.settings = settings;
        sync_hide(app);
    })
    .is_some()
}

/// One step of check mode.
#[derive(Clone, Copy, Debug)]
enum CheckStep {
    Click,
    OptionClick,
    Settings(usize),
    Quit,
}

/// Check mode, for testing without the mouse: MINIBAR_CHECK is a comma list of steps run two seconds
/// apart, each printed to stderr: "click", "option" (an Option-click), "settings:N" (paints settings
/// page N to MINIBAR_CHECK_DIR/settings_N_dark.png and _light.png) and "quit".
fn check_steps_from_env() -> Vec<CheckStep> {
    let Ok(text) = std::env::var("MINIBAR_CHECK") else {
        return Vec::new();
    };
    text.split(',')
        .filter_map(|step| match step.trim() {
            "click" => Some(CheckStep::Click),
            "option" => Some(CheckStep::OptionClick),
            "quit" => Some(CheckStep::Quit),
            other => other.strip_prefix("settings:").and_then(|page| page.parse().ok()).map(CheckStep::Settings),
        })
        .collect()
}

const CHECK_STEP_SECONDS: f64 = 2.0;

fn start_check_if_asked() {
    if with_app(|app| !app.check_steps.is_empty()) == Some(true) {
        start_timer(CHECK_STEP_SECONDS, sel!(checkStep:), true);
    }
}

pub fn on_check_step() {
    let Some(step) = with_app(|app| (!app.check_steps.is_empty()).then(|| app.check_steps.remove(0))).flatten() else {
        NSApplication::sharedApplication(main_thread()).terminate(None);
        return;
    };
    eprintln!("check: {step:?}");
    match step {
        CheckStep::Click | CheckStep::OptionClick => {
            with_app(|app| {
                let next = after_click(app.reveal, matches!(step, CheckStep::OptionClick));
                set_reveal(app, next);
                eprintln!("check: now {:?}", app.reveal);
            });
        }
        CheckStep::Settings(page) => {
            let folder = std::env::var("MINIBAR_CHECK_DIR").unwrap_or_else(|_| "/tmp".to_string());
            let saved = settings_ui::capture_page_for_checks(page, &format!("{folder}/settings_{page}"));
            eprintln!("check: settings page {page} saved {saved}");
        }
        CheckStep::Quit => NSApplication::sharedApplication(main_thread()).terminate(None),
    }
}
