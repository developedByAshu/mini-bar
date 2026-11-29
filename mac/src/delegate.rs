//! The Objective-C objects the app needs: the delegate receives launch, timers, menu, window and
//! button events; the watcher hears the list of running apps change.

use crate::{app, settings_ui, updater};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSControl, NSControlTextEditingDelegate, NSEventModifierFlags, NSEventType, NSMenu, NSMenuDelegate, NSTextFieldDelegate, NSTextView, NSWindowDelegate, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSObjectNSKeyValueObserverRegistration, NSString, NSTimer};
use std::cell::OnceCell;
use std::ffi::c_void;

const SETTINGS_THEME_DELAY_SECONDS: f64 = 0.3;
const RUNNING_APPS_KEY: &str = "runningApplications";

/// Returns the main thread marker. Every call site runs on the main thread.
pub fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("Mini Bar only runs on the main thread")
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "MiniBarDelegate"]
    pub struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            app::finish_startup();
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            app::on_quit();
        }
    }

    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            app::on_menu_opening(menu);
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, _menu: &NSMenu) {
            app::on_menu_closed();
        }
    }

    // The width box on the Behaviour page: Return saves the typed width, Escape keeps the old one.
    unsafe impl NSControlTextEditingDelegate for AppDelegate {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn control_do_command(&self, _control: &NSControl, _text_view: &NSTextView, command: Sel) -> bool {
            if command == sel!(insertNewline:) {
                settings_ui::on_width_key(true)
            } else if command == sel!(cancelOperation:) {
                settings_ui::on_width_key(false)
            } else {
                false
            }
        }
    }

    unsafe impl NSTextFieldDelegate for AppDelegate {}

    unsafe impl NSWindowDelegate for AppDelegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            settings_ui::on_closed();
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            settings_ui::on_apps_changed();
        }
    }

    impl AppDelegate {
        #[unsafe(method(hoverFired:))]
        fn hover_fired(&self, _timer: &NSTimer) {
            app::on_hover_fired();
        }

        #[unsafe(method(rehide:))]
        fn rehide(&self, _timer: &NSTimer) {
            app::on_rehide_timer();
        }

        #[unsafe(method(screensChanged:))]
        fn screens_changed(&self, _notification: &NSNotification) {
            app::on_screens_changed();
        }

        #[unsafe(method(appsChanged:))]
        fn apps_changed(&self, _notification: &NSNotification) {
            app::on_apps_changed();
        }

        #[unsafe(method(themeChanged:))]
        fn theme_changed(&self, _notification: &NSNotification) {
            // The app's own look switches a moment after this notice, so the settings window follows a little later.
            start_timer(SETTINGS_THEME_DELAY_SECONDS, sel!(settingsThemeChanged:), false);
        }

        #[unsafe(method(settingsThemeChanged:))]
        fn settings_theme_changed(&self, _timer: &NSTimer) {
            settings_ui::apply_theme();
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            settings_ui::open_settings();
        }

        #[unsafe(method(hideResetNote:))]
        fn hide_reset_note(&self, _timer: &NSTimer) {
            settings_ui::hide_reset_note();
        }

        #[unsafe(method(appsSettled:))]
        fn apps_settled(&self, _timer: &NSTimer) {
            app::on_apps_settled();
        }

        #[unsafe(method(captureCheck:))]
        fn capture_check(&self, _timer: &NSTimer) {
            app::on_capture_check();
        }

        #[unsafe(method(pressOpened:))]
        fn press_opened(&self, _timer: &NSTimer) {
            app::on_press_opened();
        }

        #[unsafe(method(updateTick:))]
        fn update_tick(&self, _timer: &NSTimer) {
            updater::on_tick();
        }

        #[unsafe(method(sectionPicked:))]
        fn section_picked(&self, sender: Option<&objc2_app_kit::NSMenuItem>) {
            if let Some(item) = sender {
                settings_ui::on_section_picked(item.tag());
            }
        }

        #[unsafe(method(checkStep:))]
        fn check_step(&self, _timer: &NSTimer) {
            app::on_check_step();
        }
    }
);

define_class!(
    // Hears NSWorkspace's list of running apps change. Unlike the launch notices, this covers background
    // apps (LSUIElement), which is what most menu bar apps are. Its notices can come on any thread, so
    // it hands them to the main thread.
    #[unsafe(super = NSObject)]
    #[name = "MiniBarAppsWatcher"]
    pub struct AppsWatcher;

    unsafe impl NSObjectProtocol for AppsWatcher {}

    impl AppsWatcher {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _key: Option<&NSString>, _object: Option<&AnyObject>, _change: Option<&NSDictionary>, _context: *mut c_void) {
            dispatch2::DispatchQueue::main().exec_async(app::on_apps_changed);
        }
    }
);

thread_local! {
    static DELEGATE: OnceCell<Retained<AppDelegate>> = const { OnceCell::new() };
    static WATCHER: OnceCell<Retained<AppsWatcher>> = const { OnceCell::new() };
}

/// Returns the app's single delegate, creating it on first use.
pub fn delegate() -> Retained<AppDelegate> {
    DELEGATE.with(|cell| cell.get_or_init(|| unsafe { msg_send![AppDelegate::alloc(main_thread()), init] }).clone())
}

/// Starts a timer that calls the delegate, also while a menu is open.
pub fn start_timer(seconds: f64, selector: Sel, repeats: bool) -> Retained<NSTimer> {
    let target = delegate();
    let target: &AnyObject = target.as_ref();
    // SAFETY: the delegate lives for the whole app, and each selector takes the timer as its one argument.
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(seconds, target, selector, None, repeats) };
    timer.setTolerance(seconds / 10.0);
    // SAFETY: the common modes constant is Foundation's own.
    unsafe { objc2_foundation::NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes) };
    timer
}

/// Subscribes to light or dark mode changes, displays coming and going, and apps starting and quitting.
pub fn watch_system_events() {
    let target = delegate();
    let target: &AnyObject = target.as_ref();
    // SAFETY: the delegate and watcher live for the whole app, and each selector takes the notification.
    unsafe {
        let theme_center = objc2_foundation::NSDistributedNotificationCenter::defaultCenter();
        let name = NSString::from_str("AppleInterfaceThemeChangedNotification");
        theme_center.addObserver_selector_name_object(target, sel!(themeChanged:), Some(&name), None);
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(target, sel!(screensChanged:), Some(objc2_app_kit::NSApplicationDidChangeScreenParametersNotification), None);
        let workspace = NSWorkspace::sharedWorkspace();
        let watcher = WATCHER.with(|cell| cell.get_or_init(|| msg_send![AppsWatcher::alloc(), init]).clone());
        workspace.addObserver_forKeyPath_options_context(&watcher, &NSString::from_str(RUNNING_APPS_KEY), NSKeyValueObservingOptions::empty(), std::ptr::null_mut());
    }
}

/// Returns true when the event being handled is a right click or a Control click, as NetSpeedGauge checks it.
pub fn current_event_asks_for_menu() -> bool {
    NSApplication::sharedApplication(main_thread()).currentEvent().is_some_and(|event| {
        matches!(event.r#type(), NSEventType::RightMouseDown | NSEventType::RightMouseUp) || event.modifierFlags().contains(NSEventModifierFlags::Control)
    })
}

/// Returns true when Option is held during the event being handled.
pub fn current_event_has_option() -> bool {
    NSApplication::sharedApplication(main_thread()).currentEvent().is_some_and(|event| event.modifierFlags().contains(NSEventModifierFlags::Option))
}
