//! The right-click menu, Juice Bar's Settings and Quit popup copied as is: the same panel, rows,
//! hover, shortcuts and placement as NetSpeedGauge's menu, scaled by the menu text size.

use crate::canvas::{self, mix, Align, Font, WEIGHT_REGULAR, WEIGHT_SEMIBOLD};
use crate::delegate::{delegate, main_thread};
use crate::theme::theme_for;
use minibar_shared::settings::{MENU_FONT_POINTS_MAX, MENU_FONT_POINTS_MIN};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAppearanceCustomization, NSAutoresizingMaskOptions, NSEvent, NSMenu, NSMenuItem, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};

// NetSpeedGauge's menu numbers at full size, drawn at MENU_SCALE at the default text size.
const ROW_HEIGHT: f64 = 32.0;
const PADDING: f64 = 5.0;
const HOVER_RADIUS: f64 = 5.0;
const ICON_POINTS: f64 = 10.0;
const ICON_CENTER_X: f64 = 22.0;
const LABEL_X: f64 = 40.0;
const RIGHT_INSET: f64 = 14.0;
const NAME_GAP: f64 = 24.0;
const MENU_SCALE: f64 = 0.8;
/// The text size NetSpeedGauge's menu numbers above are drawn at MENU_SCALE for.
const SCALE_BASE_POINTS: f64 = 9.0;
const MENU_OVERLAP_WITH_BAR: f64 = 1.0;
const MENU_PAST_ITEM: f64 = 3.0;

#[derive(Clone, Copy)]
enum MenuRow {
    Settings,
    Quit,
    /// The top padding, matching the bottom one the Quit row carries.
    Spacer,
    /// A line of muted text that only informs: no hover, no action.
    Note,
}

/// What a left click shows when every app is already on the bar.
const ALL_SHOWN_NOTE: &str = "All apps are on the menu bar";

pub struct Metrics {
    pub body: Font,
    pub strong: Font,
    pub row_height: i32,
    pub padding: i32,
    pub hover_radius: f32,
    pub icon_points: f64,
    pub icon_center_x: i32,
    pub label_x: i32,
    pub label_top: i32,
    pub right_inset: i32,
    pub name_gap: i32,
}

impl Metrics {
    pub fn new(font_points: u32) -> Self {
        let points = f64::from(font_points.clamp(MENU_FONT_POINTS_MIN, MENU_FONT_POINTS_MAX));
        let scale = MENU_SCALE * points / SCALE_BASE_POINTS;
        let length = |value: f64| (value * scale).round() as i32;
        let body = Font::system(points, WEIGHT_REGULAR);
        let row_height = length(ROW_HEIGHT);
        Self {
            label_top: (row_height - body.box_height) / 2,
            body,
            strong: Font::system(points, WEIGHT_SEMIBOLD),
            row_height,
            padding: length(PADDING),
            hover_radius: (HOVER_RADIUS * scale) as f32,
            icon_points: ICON_POINTS * scale,
            icon_center_x: length(ICON_CENTER_X),
            label_x: length(LABEL_X),
            right_inset: length(RIGHT_INSET),
            name_gap: length(NAME_GAP),
        }
    }
}

pub struct RowState {
    row: MenuRow,
    font_points: u32,
    index: usize,
    is_mouse_inside: Cell<bool>,
}

thread_local! {
    // Captures paint the menu's own background, so a PNG shows it.
    static PAINTS_BACKGROUND: Cell<bool> = const { Cell::new(false) };
}

define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "MiniBarMenuRowView"]
    #[ivars = RowState]
    pub struct MenuRowView;

    impl MenuRowView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().is_mouse_inside.set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().is_mouse_inside.set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.clicked();
        }
    }
);

define_class!(
    // Holds every row. Just before it draws, it moves the menu's window where NetSpeedGauge puts its own.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "MiniBarMenuPanelView"]
    pub struct MenuPanelView;

    impl MenuPanelView {
        #[unsafe(method(viewWillDraw))]
        fn view_will_draw(&self) {
            if let Some(window) = self.window() {
                place_menu_window(&window);
            }
            // SAFETY: this calls NSView's own method.
            let _: () = unsafe { msg_send![super(self), viewWillDraw] };
        }
    }
);

impl MenuPanelView {
    fn create(width: i32, height: f64) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(f64::from(width), height));
        let this = Self::alloc(main_thread()).set_ivars(());
        // SAFETY: initWithFrame: is NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// Returns where the menu's window goes, as NetSpeedGauge's: its top one point into the menu bar, and its
/// right edge at the end of the icon's selected background, kept on the item's screen.
pub fn menu_origin(size: NSSize, anchor: NSRect, area: NSRect) -> NSPoint {
    let top = area.origin.y + area.size.height + MENU_OVERLAP_WITH_BAR;
    let right = anchor.origin.x + anchor.size.width + MENU_PAST_ITEM;
    NSPoint::new((right - size.width).max(area.origin.x), top - size.height)
}

/// Moves an open menu's window under the Mini Bar icon. The Bar and the List use it too.
pub fn place_menu_window(window: &NSWindow) {
    let Some((anchor, area)) = crate::app::item_and_screen_frames() else {
        return;
    };
    let origin = menu_origin(window.frame().size, anchor, area);
    if window.frame().origin != origin {
        window.setFrameOrigin(origin);
    }
}

impl MenuRowView {
    fn create(row: MenuRow, index: usize, width: i32, font_points: u32) -> Retained<Self> {
        let metrics = Metrics::new(font_points);
        let height = match row {
            // The last row carries the menu's bottom padding, as in NetSpeedGauge.
            MenuRow::Quit | MenuRow::Note => metrics.row_height + metrics.padding,
            MenuRow::Spacer => metrics.padding,
            MenuRow::Settings => metrics.row_height,
        };
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(f64::from(width), f64::from(height)));
        let this = Self::alloc(main_thread()).set_ivars(RowState { row, font_points, index, is_mouse_inside: Cell::new(false) });
        // SAFETY: initWithFrame: is NSView's designated initialiser.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: the view owns the area, and AppKit keeps its owner reference only while the area is attached.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None) };
        view.addTrackingArea(&area);
        view
    }

    fn draw(&self) {
        let theme = theme_for(&self.effectiveAppearance());
        let metrics = Metrics::new(self.ivars().font_points);
        let size = self.frame().size;
        let (width, height) = (size.width as i32, size.height as i32);
        if PAINTS_BACKGROUND.with(Cell::get) {
            canvas::round_rect(0, 0, width, height, 0.0, theme.surface);
        }
        let row = self.ivars().row;
        if matches!(row, MenuRow::Spacer) {
            return;
        }
        let (row_height, padding) = (metrics.row_height, metrics.padding);
        if matches!(row, MenuRow::Note) {
            canvas::symbol(metrics.icon_center_x, row_height / 2, "checkmark.circle", metrics.icon_points, theme.muted);
            canvas::text(metrics.label_x, metrics.label_top, ALL_SHOWN_NOTE, &metrics.body, theme.muted, Align::Left);
            return;
        }
        let right = width - metrics.right_inset;
        let is_highlighted = self.ivars().is_mouse_inside.get();
        if is_highlighted {
            canvas::round_rect(padding, 0, width - padding * 2, row_height, metrics.hover_radius, mix(theme.surface, theme.text, 0.09));
        }
        let font = if is_highlighted { &metrics.strong } else { &metrics.body };
        let (icon, label, key) = match row {
            MenuRow::Settings => ("gearshape", "Settings", "⌘,"),
            _ => ("power", "Quit", "⌘Q"),
        };
        canvas::symbol(metrics.icon_center_x, row_height / 2, icon, metrics.icon_points, if is_highlighted { theme.text } else { theme.muted });
        canvas::text(metrics.label_x, metrics.label_top, label, font, theme.text, Align::Left);
        canvas::text_ink_right(right, metrics.label_top, key, &metrics.body, theme.muted);
    }

    /// Runs the row's own hidden item, which holds its action and shortcut, then closes the menu.
    fn clicked(&self) {
        if matches!(self.ivars().row, MenuRow::Spacer | MenuRow::Note) {
            return;
        }
        let Some(panel) = self.enclosingMenuItem() else {
            return;
        };
        // SAFETY: the panel item is alive while its view is on screen, so its menu is too.
        let Some(menu) = (unsafe { panel.menu() }) else {
            return;
        };
        menu.cancelTracking();
        menu.performActionForItemAtIndex(self.ivars().index as isize);
    }
}

fn action_item(action: Option<Sel>, key: &str) -> Retained<NSMenuItem> {
    // SAFETY: each action is one the delegate or the application answers.
    unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(main_thread()), &NSString::new(), action, &NSString::from_str(key)) }
}

fn settings_item() -> Retained<NSMenuItem> {
    let item = action_item(Some(sel!(openSettings:)), ",");
    let target = delegate();
    let target: &AnyObject = target.as_ref();
    // SAFETY: the delegate lives for the whole app.
    unsafe { item.setTarget(Some(target)) };
    item
}

/// Returns the popup's width: the longest label in its hover weight, the gap, the wider shortcut and the right inset.
fn popup_width(metrics: &Metrics) -> i32 {
    let longest = ["Settings", "Quit"].iter().map(|label| canvas::text_width(label, &metrics.strong)).max().unwrap_or(0);
    let shortcut = ["⌘,", "⌘Q"].iter().map(|key| canvas::text_width(key, &metrics.body)).max().unwrap_or(0);
    metrics.label_x + longest + metrics.name_gap + shortcut + metrics.right_inset
}

/// Fills the menu with Settings and Quit drawn inside ONE panel item, as NetSpeedGauge does. Each row
/// keeps a hidden item of its own, so its action and shortcut (⌘, and ⌘Q) work while the menu is open.
pub fn show_menu(menu: &NSMenu, font_points: u32) {
    let width = popup_width(&Metrics::new(font_points));
    let list = [(action_item(None, ""), MenuRow::Spacer), (settings_item(), MenuRow::Settings), (action_item(Some(sel!(terminate:)), "q"), MenuRow::Quit)];
    fill_menu(menu, list, width, font_points);
}

/// Fills the menu with one line saying every app is already on the bar, for a left click when nothing is
/// tucked away. The right click still gives Settings and Quit.
pub fn show_all_shown_note(menu: &NSMenu, font_points: u32) {
    let metrics = Metrics::new(font_points);
    let width = metrics.label_x + canvas::text_width(ALL_SHOWN_NOTE, &metrics.body) + metrics.right_inset;
    let list = [(action_item(None, ""), MenuRow::Spacer), (action_item(None, ""), MenuRow::Note)];
    fill_menu(menu, list, width, font_points);
}

/// Puts the rows, each with its hidden item, into one panel item that fills the menu.
fn fill_menu<const N: usize>(menu: &NSMenu, list: [(Retained<NSMenuItem>, MenuRow); N], width: i32, font_points: u32) {
    menu.removeAllItems();
    let rows = RefCell::new(Vec::<Retained<MenuRowView>>::new());
    for (index, (item, row)) in list.into_iter().enumerate() {
        item.setHidden(true);
        item.setAllowsKeyEquivalentWhenHidden(true);
        menu.addItem(&item);
        rows.borrow_mut().push(MenuRowView::create(row, index, width, font_points));
    }
    let rows = rows.into_inner();
    let height: f64 = rows.iter().map(|view| view.frame().size.height).sum();
    let panel = MenuPanelView::create(width, height);
    let mut offset = 0.0;
    for view in &rows {
        let row_height = view.frame().size.height;
        view.setFrameOrigin(NSPoint::new(0.0, height - offset - row_height));
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        panel.addSubview(view);
        offset += row_height;
    }
    // macOS can make a menu wider than its content; the panel stretches so no empty band shows.
    panel.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    let panel_item = NSMenuItem::new(main_thread());
    panel_item.setView(Some(&panel));
    menu.addItem(&panel_item);
}

/// Paints the open menu to a PNG as the Mac shows it, for checks.
pub fn capture_open_menu(menu: &NSMenu, path: &str) -> bool {
    let view = menu.itemArray().iter().find_map(|item| item.view()).and_then(|view| view.window()).and_then(|window| window.contentView());
    PAINTS_BACKGROUND.with(|cell| cell.set(true));
    let painted = view.is_some_and(|view| crate::surface::capture_view(&view, path));
    PAINTS_BACKGROUND.with(|cell| cell.set(false));
    painted
}
