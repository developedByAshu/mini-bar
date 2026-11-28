//! The helper's side of hiding: MenuBarAgent's assessment mode assertion, reached through the private
//! MenuBarClientCore framework. See `helper_main.rs` for why it runs in its own process.

use block2::RcBlock;
use minibar_shared::rules::is_plain_bundle_id;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSArray, NSNumber, NSString};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::BufRead;

const FRAMEWORK_PATH: &str = "/System/Library/PrivateFrameworks/MenuBarClientCore.framework/MenuBarClientCore";
const RTLD_NOW: c_int = 2;
/// Every numbered system item stays: battery, clock, Wi-Fi, Control Centre and any a later macOS adds.
/// Icey found that with fewer numbers allowed, Screen Mirroring vanished from the bar.
const SYSTEM_ITEMS: u16 = 255;

extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
}

thread_local! {
    static CURRENT: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// One order from Mini Bar.
#[derive(Debug, PartialEq, Eq)]
pub enum Order {
    Hide(Vec<String>),
    Show,
}

/// Reads one line of the pipe. Unknown lines are ignored, and so are ids with anything but letters,
/// digits, dots and hyphens.
pub fn parse_order(line: &str) -> Option<Order> {
    let line = line.trim();
    if line == "show" {
        return Some(Order::Show);
    }
    let ids = line.strip_prefix("hide")?;
    if !ids.is_empty() && !ids.starts_with(' ') {
        return None;
    }
    Some(Order::Hide(ids.split(',').map(str::trim).filter(|id| is_plain_bundle_id(id)).map(String::from).collect()))
}

fn classes() -> Option<(&'static AnyClass, &'static AnyClass)> {
    let path = CString::new(FRAMEWORK_PATH).ok()?;
    // SAFETY: the path is a valid C string; a missing framework returns null.
    if unsafe { dlopen(path.as_ptr(), RTLD_NOW) }.is_null() {
        return None;
    }
    Some((AnyClass::get(c"MBAssessmentModeConfiguration")?, AnyClass::get(c"MBAssessmentModeAssertion")?))
}

/// Returns true when this macOS offers the assessment mode hide.
pub fn is_available() -> bool {
    classes().is_some_and(|(configuration, assertion)| {
        configuration.instance_method(sel!(initWithAllowedSystemItems:allowedBundleIdentifiers:)).is_some()
            && assertion.instance_method(sel!(activateWithConfiguration:completionHandler:)).is_some()
    })
}

/// Starts a hide that keeps only `allowed` apps' icons, then ends the previous one. Live hides combine
/// by allowing what any of them allows, so the new one goes on before the old one goes off.
fn hide(allowed: &[String]) {
    let Some((configuration_class, assertion_class)) = classes() else {
        eprintln!("minibar helper: assessment mode is not available on this macOS");
        return;
    };
    let system: Vec<Retained<NSNumber>> = (0..=SYSTEM_ITEMS).map(NSNumber::new_u16).collect();
    let system = NSArray::from_retained_slice(&system);
    let ids: Vec<Retained<NSString>> = allowed.iter().map(|id| NSString::from_str(id)).collect();
    let ids = NSArray::from_retained_slice(&ids);
    // SAFETY: both classes answer these selectors, checked in `is_available`; init returns nil on failure.
    let assertion = unsafe {
        let configuration: Allocated<AnyObject> = msg_send![configuration_class, alloc];
        let configuration: Option<Retained<AnyObject>> = msg_send![configuration, initWithAllowedSystemItems: &*system, allowedBundleIdentifiers: &*ids];
        let assertion: Allocated<AnyObject> = msg_send![assertion_class, alloc];
        let assertion: Option<Retained<AnyObject>> = msg_send![assertion, init];
        let (Some(configuration), Some(assertion)) = (configuration, assertion) else {
            eprintln!("minibar helper: could not create the hide");
            return;
        };
        let done = RcBlock::new(|error: *mut AnyObject| {
            if !error.is_null() {
                // SAFETY: the error is an NSError, which answers description.
                let description: Option<Retained<NSString>> = msg_send![error, description];
                let description = description.map(|text| text.to_string()).unwrap_or_default();
                // Ending a hide reports "cancellation" to its own handler; that is the swap working, not a refusal.
                if !description.contains("cancellation") {
                    eprintln!("minibar helper: MenuBarAgent refused the hide: {description}");
                }
            }
        });
        let _: () = msg_send![&*assertion, activateWithConfiguration: &*configuration, completionHandler: &*done];
        assertion
    };
    let previous = CURRENT.with(|cell| cell.borrow_mut().replace(assertion));
    if let Some(previous) = previous {
        end(&previous);
    }
}

fn end(assertion: &AnyObject) {
    // SAFETY: invalidate takes no arguments and is safe to call more than once.
    let _: () = unsafe { msg_send![assertion, invalidate] };
}

/// Ends the hide, if one is on.
fn show() {
    if let Some(previous) = CURRENT.with(|cell| cell.borrow_mut().take()) {
        end(&previous);
    }
}

fn apply(order: Order) {
    match order {
        Order::Hide(allowed) => hide(&allowed),
        Order::Show => show(),
    }
}

/// Runs the helper: reads orders from stdin on a thread, applies them on the main thread, and ends the
/// hide and exits when the pipe closes.
pub fn run_helper() {
    let marker = MainThreadMarker::new().expect("the helper starts on the main thread");
    let application = NSApplication::sharedApplication(marker);
    application.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(order) = parse_order(&line) {
                dispatch2::DispatchQueue::main().exec_async(move || apply(order));
            }
        }
        dispatch2::DispatchQueue::main().exec_async(|| {
            show();
            std::process::exit(0);
        });
    });
    application.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hide_and_show_orders() {
        assert_eq!(parse_order("show\n"), Some(Order::Show));
        assert_eq!(parse_order("hide a.b, c.d ,\n"), Some(Order::Hide(vec!["a.b".into(), "c.d".into()])));
        assert_eq!(parse_order("hide "), Some(Order::Hide(vec![])));
        assert_eq!(parse_order("nonsense"), None);
        assert_eq!(parse_order("hidden a"), None);
        assert_eq!(parse_order("hide a.b,c d,e_f,g-h"), Some(Order::Hide(vec!["a.b".into(), "g-h".into()])));
    }
}
