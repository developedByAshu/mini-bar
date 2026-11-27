//! The Mini Bar icon in the menu bar. Every style draws as a template image, so it follows the menu
//! bar's light, dark and tinted looks for free. The fridge door is shut while icons are tucked away
//! and open, with its shelves, while they are out.

use crate::delegate::{delegate, main_thread};
use block2::RcBlock;
use minibar_shared::icon::IconStyle;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSColor, NSEvent, NSEventMask, NSImage, NSImageSymbolConfiguration, NSStatusBar, NSStatusItem, NSTrackingArea, NSTrackingAreaOptions, NSVariableStatusItemLength, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// Point size of the drawn fridge.
const FRIDGE_SIZE: f64 = 16.0;
/// Point size of the SF Symbol styles, matching the system's own menu bar icons.
const SYMBOL_POINTS: f64 = 14.0;
/// Keeps the item's place across launches once the user ⌘-drags it.
const AUTOSAVE_NAME: &str = "minibar";

/// Creates the menu bar item, tucked away.
pub fn create_status_icon(style: IconStyle) -> Retained<NSStatusItem> {
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    item.setAutosaveName(Some(&NSString::from_str(AUTOSAVE_NAME)));
    update_status_icon(&item, style, false, false);
    item
}

define_class!(
    // Lies over the button and watches the pointer for "Show on hover". It takes no clicks, so the button
    // keeps every click, as Juice Bar's hover view does.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "MiniBarIconHoverView"]
    pub struct IconHoverView;

    impl IconHoverView {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            crate::app::on_icon_enter();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            crate::app::on_icon_exit();
        }
    }
);

/// Sends the button's left and right clicks to the delegate, and watches the pointer resting on it.
pub fn watch_clicks_and_hover(item: &NSStatusItem) {
    let Some(button) = item.button(main_thread()) else {
        return;
    };
    let target = delegate();
    let target: &AnyObject = target.as_ref();
    // SAFETY: the delegate lives for the whole app and answers iconClicked:.
    unsafe {
        button.setTarget(Some(target));
        button.setAction(Some(sel!(iconClicked:)));
    }
    button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    let this = IconHoverView::alloc(main_thread()).set_ivars(());
    // SAFETY: initWithFrame: is NSView's designated initialiser.
    let view: Retained<IconHoverView> = unsafe { msg_send![super(this), initWithFrame: button.bounds()] };
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    let options = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
    let owner: &AnyObject = view.as_ref();
    // SAFETY: the view owns the area, and AppKit keeps its owner reference only while the area is attached.
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None) };
    view.addTrackingArea(&area);
    button.addSubview(&view);
}

/// Redraws the icon for its style and state. `is_empty` (nothing placed yet) gets its own tooltip.
pub fn update_status_icon(item: &NSStatusItem, style: IconStyle, is_open: bool, is_empty: bool) {
    let Some(button) = item.button(main_thread()) else {
        return;
    };
    if let Some(image) = icon_image(style, is_open) {
        button.setImage(Some(&image));
    }
    let tip = match (is_empty, is_open) {
        (true, _) => "Mini Bar: choose icons to tuck away in Settings (right-click)",
        (false, true) => "Mini Bar: click to tuck icons away",
        (false, false) => "Mini Bar: click to show hidden icons, Option-click for all",
    };
    button.setToolTip(Some(&NSString::from_str(tip)));
}

/// Returns the image for a style: the drawn fridge, or the style's SF Symbol.
pub fn icon_image(style: IconStyle, is_open: bool) -> Option<Retained<NSImage>> {
    let Some(name) = style.symbol(is_open) else {
        return Some(fridge_image(FRIDGE_SIZE, is_open));
    };
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), Some(&NSString::from_str("Mini Bar")))?;
    let configuration = NSImageSymbolConfiguration::configurationWithPointSize_weight(SYMBOL_POINTS, 0.0);
    let image = image.imageWithSymbolConfiguration(&configuration).unwrap_or(image);
    image.setTemplate(true);
    Some(image)
}

/// Draws the fridge as a template image. The drawing runs at display time, so it stays sharp on any screen.
pub fn fridge_image(size: f64, is_open: bool) -> Retained<NSImage> {
    let handler = RcBlock::new(move |_rect: NSRect| -> Bool {
        NSColor::blackColor().setStroke();
        crate::canvas::fridge_paths(0.0, 0.0, size, false, is_open).iter().for_each(|path| path.stroke());
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(size, size), false, &handler);
    image.setTemplate(true);
    image
}
