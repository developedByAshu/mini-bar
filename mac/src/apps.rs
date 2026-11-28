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
    fn AXUIElementPerformAction(element: AxElement, action: *const c_void) -> i32;
    fn AXValueGetValue(value: AxElement, kind: u32, out: *mut c_void) -> bool;
}

/// kAXValueCGPointType and kAXValueCGSizeType.
const AX_VALUE_POINT: u32 = 1;
const AX_VALUE_SIZE: u32 = 2;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> CgPoint;
    fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, point: CgPoint, button: u32) -> *const c_void;
    fn CGEventPost(tap: u32, event: *const c_void);
    fn CGWarpMouseCursorPosition(point: CgPoint) -> i32;
}

/// A CGPoint: screen points from the top left of the main display.
#[repr(C)]
#[derive(Clone, Copy)]
struct CgPoint {
    x: f64,
    y: f64,
}

/// kCGEventRightMouseDown, kCGEventRightMouseUp, kCGMouseButtonRight and kCGHIDEventTap.
const RIGHT_MOUSE_DOWN: u32 = 3;
const RIGHT_MOUSE_UP: u32 = 4;
const RIGHT_BUTTON: u32 = 1;
const HID_EVENT_TAP: u32 = 0;

/// kCGWindowListOptionOnScreenOnly.
const WINDOWS_ON_SCREEN: u32 = 1;
/// kCGPopUpMenuWindowLevel: the level an app's open menu sits at.
const MENU_WINDOW_LEVEL: i64 = 101;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: *const c_void);
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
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

/// Returns the running apps among `ids`, with their names and Dock icons, for the Bar and the List.
pub fn running_apps_among(ids: &[String]) -> Vec<MenuBarApp> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let mut found: Vec<MenuBarApp> = running.iter().filter(|app| app.bundleIdentifier().is_some_and(|id| ids.contains(&id.to_string()))).filter_map(|app| describe(&app)).collect();
    found.dedup_by(|a, b| a.bundle_id == b.bundle_id);
    found
}

/// Presses an app's first menu bar icon through Accessibility, which opens its menu as a click would.
/// Returns false without the permission, or when the app or its icon is not there.
pub fn press_menu_bar_item(bundle_id: &str) -> bool {
    if !has_accessibility() {
        return false;
    }
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle_id));
    let Some(app) = running.iter().next() else {
        return false;
    };
    // SAFETY: every element copied here is released before returning; attribute and action names are
    // NSStrings, toll-free bridged to CFString, and the array's items are borrowed, not owned.
    unsafe {
        let application = AXUIElementCreateApplication(app.processIdentifier());
        if application.is_null() {
            return false;
        }
        AXUIElementSetMessagingTimeout(application, 0.5);
        let mut pressed = false;
        let mut bar: AxElement = std::ptr::null();
        if AXUIElementCopyAttributeValue(application, Retained::as_ptr(&NSString::from_str("AXExtrasMenuBar")).cast(), &mut bar) == AX_SUCCESS && !bar.is_null() {
            let mut children: AxElement = std::ptr::null();
            if AXUIElementCopyAttributeValue(bar, Retained::as_ptr(&NSString::from_str("AXChildren")).cast(), &mut children) == AX_SUCCESS && !children.is_null() {
                if CFArrayGetCount(children) > 0 {
                    let item = CFArrayGetValueAtIndex(children, 0);
                    pressed = AXUIElementPerformAction(item, Retained::as_ptr(&NSString::from_str("AXPress")).cast()) == AX_SUCCESS;
                }
                CFRelease(children);
            }
            CFRelease(bar);
        }
        CFRelease(application);
        pressed
    }
}

/// Returns true while an app has a menu open on screen. Window owners and levels need no permission.
pub fn has_open_menu(bundle_id: &str) -> bool {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle_id));
    let Some(pid) = running.iter().next().map(|app| i64::from(app.processIdentifier())) else {
        return false;
    };
    // SAFETY: the list is a CFArray of CFDictionary, toll-free bridged to NSArray of NSDictionary, and is
    // released by the Retained it is moved into.
    let windows: Option<Retained<objc2_foundation::NSArray<NSDictionary<NSString, objc2::runtime::AnyObject>>>> = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(WINDOWS_ON_SCREEN, 0) as *mut _) };
    let number = |window: &NSDictionary<NSString, objc2::runtime::AnyObject>, key: &str| {
        window.objectForKey(&NSString::from_str(key)).and_then(|value| value.downcast::<NSNumber>().ok()).map(|value| value.longLongValue())
    };
    windows.is_some_and(|windows| windows.iter().any(|window| number(&window, "kCGWindowOwnerPID") == Some(pid) && number(&window, "kCGWindowLayer") == Some(MENU_WINDOW_LEVEL)))
}

/// Returns where an app's first menu bar icon is, as (x, y, width, height) in screen points with the
/// origin at the top left of the main display, the space Accessibility and screen capture share.
/// None without Accessibility, or when the app has no icon on screen (hidden, or behind a notch).
pub fn menu_bar_item_rect(bundle_id: &str) -> Option<(f64, f64, f64, f64)> {
    if !has_accessibility() {
        return None;
    }
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle_id));
    item_rect_of(running.iter().next()?.processIdentifier())
}

/// Returns where the app with process `pid` has its first menu bar icon; see `menu_bar_item_rect`.
fn item_rect_of(pid: i32) -> Option<(f64, f64, f64, f64)> {
    // SAFETY: every element copied here is released before returning; the AXValues are read into
    // matching CGPoint and CGSize layouts (two f64 each).
    unsafe {
        let application = AXUIElementCreateApplication(pid);
        if application.is_null() {
            return None;
        }
        AXUIElementSetMessagingTimeout(application, 0.5);
        let mut rect = None;
        let copy = |element: AxElement, name: &str| {
            let mut value: AxElement = std::ptr::null();
            let found = AXUIElementCopyAttributeValue(element, Retained::as_ptr(&NSString::from_str(name)).cast(), &mut value) == AX_SUCCESS && !value.is_null();
            found.then_some(value)
        };
        if let Some(bar) = copy(application, "AXExtrasMenuBar") {
            if let Some(children) = copy(bar, "AXChildren") {
                if CFArrayGetCount(children) > 0 {
                    let item = CFArrayGetValueAtIndex(children, 0);
                    let (position, size) = (copy(item, "AXPosition"), copy(item, "AXSize"));
                    if let (Some(position), Some(size)) = (position, size) {
                        let mut point = [0.0_f64; 2];
                        let mut extent = [0.0_f64; 2];
                        if AXValueGetValue(position, AX_VALUE_POINT, point.as_mut_ptr().cast()) && AXValueGetValue(size, AX_VALUE_SIZE, extent.as_mut_ptr().cast()) && extent[0] > 1.0 && extent[1] > 1.0 {
                            rect = Some((point[0], point[1], extent[0], extent[1]));
                        }
                    }
                    position.into_iter().chain(size).for_each(|value| CFRelease(value));
                }
                CFRelease(children);
            }
            CFRelease(bar);
        }
        CFRelease(application);
        rect
    }
}

/// Returns where every running app's first menu bar icon is, by bundle id, for telling a drawn icon from
/// a hidden one: macOS keeps reporting a position for an icon it hid, and that spot overlaps another.
/// Background-only apps cannot show an icon, so they are not asked, and each app is asked by its own
/// process rather than looked up again by id.
pub fn all_menu_bar_item_rects() -> Vec<(String, (f64, f64, f64, f64))> {
    if !has_accessibility() {
        return Vec::new();
    }
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() != NSApplicationActivationPolicy::Prohibited)
        .filter_map(|app| app.bundleIdentifier().map(|id| (id.to_string(), app.processIdentifier())))
        .filter(|(id, _)| id != OWN_ID && id != HELPER_ID)
        .filter_map(|(id, pid)| item_rect_of(pid).map(|rect| (id, rect)))
        .collect()
}

/// The folders apps are installed in, searched one level of subfolders deep (an app inside a vendor
/// folder, as some installers do).
const APP_FOLDERS: [&str; 4] = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities"];

/// Returns every running app that can show a menu bar icon: background-only processes cannot, so they
/// never need a place in the allow list.
pub fn running_ui_ids() -> BTreeSet<String> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() != NSApplicationActivationPolicy::Prohibited)
        .filter_map(|app| app.bundleIdentifier())
        .map(|id| id.to_string())
        .collect()
}

/// Returns the bundle ids of the apps installed in the usual folders and the user's own Applications.
/// Allowing an app that is not running changes nothing, so listing them up front keeps the hide the
/// same as apps start, instead of swapping it (which made the menu bar jump).
pub fn installed_app_ids() -> BTreeSet<String> {
    let home_apps = std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join("Applications"));
    let folders = APP_FOLDERS.iter().map(std::path::PathBuf::from).chain(home_apps);
    let mut ids = BTreeSet::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "app") {
                ids.extend(bundle_id_at(&path));
            } else if path.is_dir() {
                let inner = std::fs::read_dir(&path).into_iter().flatten().flatten().map(|inner| inner.path()).filter(|inner| inner.extension().is_some_and(|ext| ext == "app"));
                ids.extend(inner.filter_map(|inner| bundle_id_at(&inner)));
            }
        }
    }
    ids
}

/// Reads an app bundle's id from its Info.plist.
fn bundle_id_at(path: &std::path::Path) -> Option<String> {
    let bundle = objc2_foundation::NSBundle::bundleWithPath(&NSString::from_str(&path.to_string_lossy()))?;
    bundle.bundleIdentifier().map(|id| id.to_string())
}

/// Right-clicks an app's menu bar icon, which opens its right-click menu where it has one: Accessibility's
/// press only acts as a left click. The pointer is put straight back where it was. Returns false when
/// the icon is not on the bar or Accessibility is off (posting clicks needs it).
pub fn right_click_menu_bar_item(bundle_id: &str) -> bool {
    let Some((x, y, width, height)) = menu_bar_item_rect(bundle_id) else {
        return false;
    };
    let target = CgPoint { x: x + width / 2.0, y: y + height / 2.0 };
    // SAFETY: each event is created, posted and released here; a null source is allowed.
    unsafe {
        let here = CGEventCreate(std::ptr::null());
        let back = (!here.is_null()).then(|| CGEventGetLocation(here));
        if !here.is_null() {
            CFRelease(here);
        }
        for kind in [RIGHT_MOUSE_DOWN, RIGHT_MOUSE_UP] {
            let event = CGEventCreateMouseEvent(std::ptr::null(), kind, target, RIGHT_BUTTON);
            if event.is_null() {
                return false;
            }
            CGEventPost(HID_EVENT_TAP, event);
            CFRelease(event);
        }
        if let Some(back) = back {
            CGWarpMouseCursorPosition(back);
        }
    }
    true
}
