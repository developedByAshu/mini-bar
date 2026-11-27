//! The running apps, and which of them put icons in the menu bar.
//!
//! macOS 27 draws every app's menu bar icons inside MenuBarAgent, so there are no windows to list.
//! Each app still publishes its icons through Accessibility under its "extras menu bar", which needs
//! the Accessibility permission. Without it, every running background app is listed instead.

use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationPolicy, NSImage, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use std::collections::BTreeSet;
use std::ffi::c_void;

/// Mini Bar's own id. Its icon is never hidden.
pub const OWN_ID: &str = "com.developedbyashu.minibar";
const HELPER_ID: &str = "com.developedbyashu.minibar.helper";
/// Apps whose items are the system's own, which a hide never touches.
const SYSTEM_IDS: [&str; 4] = ["com.apple.controlcenter", "com.apple.systemuiserver", "com.apple.MenuBarAgent", "com.apple.Spotlight"];

type AxElement = *const c_void;
const AX_SUCCESS: i32 = 0;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> AxElement;
    fn AXUIElementCopyAttributeValue(element: AxElement, attribute: *const c_void, value: *mut AxElement) -> i32;
    fn AXUIElementGetAttributeValueCount(element: AxElement, attribute: *const c_void, count: *mut isize) -> i32;
    fn AXUIElementSetMessagingTimeout(element: AxElement, seconds: f32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: *const c_void);
}

/// A running app that can be placed in a section.
#[derive(Clone, Debug)]
pub struct MenuBarApp {
    pub bundle_id: String,
    pub name: String,
    pub icon: Option<Retained<NSImage>>,
}

/// Returns true when Mini Bar may read other apps' menu bar icons.
pub fn has_accessibility() -> bool {
    // SAFETY: no arguments.
    unsafe { AXIsProcessTrusted() }
}

/// Asks macOS to show its Accessibility prompt for Mini Bar.
pub fn ask_for_accessibility() {
    let key = NSString::from_str("AXTrustedCheckOptionPrompt");
    let options = NSDictionary::from_retained_objects(&[&*key], &[NSNumber::new_bool(true)]);
    // SAFETY: an NSDictionary is toll-free bridged to the CFDictionary the call takes.
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast()) };
}

/// Counts an app's menu bar icons through Accessibility. Zero when it has none or cannot be asked.
fn menu_bar_icon_count(pid: i32) -> isize {
    // SAFETY: the element is released below; attribute names are NSStrings, toll-free bridged to CFString.
    unsafe {
        let application = AXUIElementCreateApplication(pid);
        if application.is_null() {
            return 0;
        }
        AXUIElementSetMessagingTimeout(application, 0.25);
        let extras = NSString::from_str("AXExtrasMenuBar");
        let mut bar: AxElement = std::ptr::null();
        let mut count = 0;
        if AXUIElementCopyAttributeValue(application, Retained::as_ptr(&extras).cast(), &mut bar) == AX_SUCCESS && !bar.is_null() {
            let children = NSString::from_str("AXChildren");
            if AXUIElementGetAttributeValueCount(bar, Retained::as_ptr(&children).cast(), &mut count) != AX_SUCCESS {
                count = 0;
            }
            CFRelease(bar);
        }
        CFRelease(application);
        count
    }
}

/// Apple's own background apps that do put an icon in the menu bar, kept when Accessibility is off.
const APPLE_MENU_BAR_IDS: [&str; 1] = ["com.apple.weather.menu"];

fn is_listed(id: &str) -> bool {
    id != OWN_ID && id != HELPER_ID && !SYSTEM_IDS.contains(&id)
}

/// Without Accessibility the icons cannot be counted, so Apple's many background agents are left out,
/// bar the few known to show an icon.
fn is_likely_menu_bar_app(id: &str) -> bool {
    !id.starts_with("com.apple.") || APPLE_MENU_BAR_IDS.contains(&id)
}

/// Returns every running app with a bundle id. The allow list is built from these.
pub fn running_ids() -> BTreeSet<String> {
    NSWorkspace::sharedWorkspace().runningApplications().iter().filter_map(|app| app.bundleIdentifier()).map(|id| id.to_string()).collect()
}

fn describe(app: &NSRunningApplication) -> Option<MenuBarApp> {
    let bundle_id = app.bundleIdentifier()?.to_string();
    let name = app.localizedName().map_or_else(|| bundle_id.clone(), |name| name.to_string());
    Some(MenuBarApp { bundle_id, name, icon: app.icon() })
}

/// Returns the running apps that show menu bar icons, by name. Without Accessibility, every running
/// background app (the kind that lives in the menu bar) is listed, since the icons cannot be counted.
pub fn menu_bar_apps() -> Vec<MenuBarApp> {
    let trusted = has_accessibility();
    let mut apps: Vec<MenuBarApp> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.bundleIdentifier().is_some_and(|id| is_listed(&id.to_string())))
        .filter(|app| {
            if trusted {
                menu_bar_icon_count(app.processIdentifier()) > 0
            } else {
                app.activationPolicy() == NSApplicationActivationPolicy::Accessory && app.bundleIdentifier().is_some_and(|id| is_likely_menu_bar_app(&id.to_string()))
            }
        })
        .filter_map(|app| describe(&app))
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps.dedup_by(|a, b| a.bundle_id == b.bundle_id);
    apps
}

/// Returns true when this copy of the app runs from the Applications folder. macOS 27 keeps an app's
/// icon through a hide only when it is installed there (measured on 27.2: the same app run from any
/// other folder lost its icon even though it was allowed).
pub fn runs_from_applications() -> bool {
    std::env::current_exe().is_ok_and(|path| path.starts_with("/Applications/"))
}
