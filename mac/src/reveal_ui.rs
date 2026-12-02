//! The Bar and the List: what a click on the Mini Bar icon opens. Both are drawn inside a menu, as Juice
//! Bar's menu is, so they open under the icon, close on a click outside or Escape, and take the menu's
//! look. The Bar lays the tucked away apps' icons out in a strip; the List puts each on a row with its
//! name, both in the order set on the Items page. A click on an app opens its own menu.
//!
//! The icons are the apps' own Dock icons: drawing their menu bar glyphs would need Screen Recording.

use crate::canvas::{self, mix, Align};
use crate::delegate::main_thread;
use crate::menu_ui::{place_menu_window, Metrics};

/// Room added to each Bar icon's width, split either side of it: the gap between two icons.
const BAR_TILE_ROOM: i32 = 16;
/// Room past the menu's own padding at each end of the Bar.
const BAR_END_ROOM: i32 = 6;
use crate::glyphs::MenuGlyph;
use crate::theme::theme_for;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAppearanceCustomization, NSEvent, NSImage, NSMenu, NSMenuItem, NSTrackingArea, NSTrackingAreaOptions, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};

const EMPTY_TEXT: &str = "No hidden apps are running";

/// One tucked away app shown in the Bar or the List.
#[derive(Clone)]
pub struct PanelItem {
    pub bundle_id: String,
    pub name: String,
    pub icon: Option<Retained<NSImage>>,
    /// The app's own menu bar icon, when it was captured: its monochrome ink in the text colour, as on
    /// the bar, and any parts with a colour of their own in that colour.
    pub glyph: Option<MenuGlyph>,
}

/// The largest width a glyph may take, in icon heights, so a wide one (a speed readout) stays tidy.
const GLYPH_MAX_WIDTHS: f64 = 4.0;

/// Returns the size a glyph draws at for an icon `size` tall. A glyph that fits is drawn at the exact
/// size it was captured at, pixel for pixel, as stretching a capture blurs it; a larger one is scaled
/// down to fit. Either way it is at most `GLYPH_MAX_WIDTHS` icon heights wide.
fn glyph_size(glyph: &MenuGlyph, size: i32) -> (i32, i32) {
    let natural = glyph.size();
    if natural.height <= 0.0 || natural.width <= 0.0 {
        return (size, size);
    }
    let max_width = f64::from(size) * GLYPH_MAX_WIDTHS;
    let scale = (f64::from(size) / natural.height).min(max_width / natural.width).min(1.0);
    ((natural.width * scale).round().max(1.0) as i32, (natural.height * scale).round().max(1.0) as i32)
}

pub struct PanelState {
    items: RefCell<Vec<PanelItem>>,
    is_list: bool,
    font_points: u32,
    hover: Cell<Option<usize>>,
    /// The item under the press, opened if the button comes up on it.
    press: Cell<Option<usize>>,
}

thread_local! {
    // Captures paint the menu's own background, so a PNG shows it.
    static PAINTS_BACKGROUND: Cell<bool> = const { Cell::new(false) };
}

define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "MiniBarRevealView"]
    #[ivars = PanelState]
    pub struct RevealView;

    impl RevealView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(viewWillDraw))]
        fn view_will_draw(&self) {
            if let Some(window) = self.window() {
                place_menu_window(&window);
            }
            // SAFETY: this calls NSView's own method.
            let _: () = unsafe { msg_send![super(self), viewWillDraw] };
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.set_hover(self.index_at(self.point_of(event)));
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            self.set_hover(self.index_at(self.point_of(event)));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_hover(None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().press.set(self.index_at(self.point_of(event)));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.released(event, false);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.ivars().press.set(self.index_at(self.point_of(event)));
        }

        // A right click opens the app's own right-click menu, as on the bar.
        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.released(event, true);
        }
    }
);

impl RevealView {
    fn create(items: Vec<PanelItem>, is_list: bool, font_points: u32) -> Retained<Self> {
        let state = PanelState { items: RefCell::new(items), is_list, font_points, hover: Cell::new(None), press: Cell::new(None) };
        let this = Self::alloc(main_thread()).set_ivars(state);
        // SAFETY: initWithFrame: is NSView's designated initialiser.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let (width, height) = view.size();
        view.setFrameSize(NSSize::new(f64::from(width), f64::from(height)));
        let options = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: the view owns the area, and AppKit keeps its owner reference only while the area is attached.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None) };
        view.addTrackingArea(&area);
        view
    }

    fn metrics(&self) -> Metrics {
        Metrics::new(self.ivars().font_points)
    }

    fn count(&self) -> usize {
        self.ivars().items.borrow().len()
    }

    /// The List always shows rows; an empty Bar shows the one "nothing here" row too.
    fn is_rows(&self) -> bool {
        self.ivars().is_list || self.count() == 0
    }

    /// Returns the Bar's icon size, and its tile's width and height: slim, so the strip sits close to
    /// the menu bar's own height. The menu adds a few points of its own above and below.
    fn bar_tile(metrics: &Metrics) -> (i32, i32, i32) {
        let icon = (f64::from(metrics.row_height) * 0.62).round() as i32;
        (icon, icon + BAR_TILE_ROOM, icon + 4)
    }

    /// The Bar's room at each end, left and right only.
    fn bar_side(metrics: &Metrics) -> i32 {
        metrics.padding + BAR_END_ROOM
    }

    fn size(&self) -> (i32, i32) {
        let metrics = self.metrics();
        let count = self.count() as i32;
        if !self.is_rows() {
            let tile_height = Self::bar_tile(&metrics).2;
            return (Self::bar_side(&metrics) * 2 + self.tile_widths().iter().sum::<i32>(), tile_height);
        }
        let names: Vec<String> = if count == 0 { vec![EMPTY_TEXT.to_string()] } else { self.ivars().items.borrow().iter().map(|item| item.name.clone()).collect() };
        let longest = names.iter().map(|name| canvas::text_width(name, &metrics.body)).max().unwrap_or(0);
        // The same room after the longest name as before the icons, so the List is even on both sides.
        let width = self.list_label_x(&metrics) + longest + Self::list_side(&metrics);
        (width, metrics.padding * 2 + metrics.row_height * count.max(1))
    }

    /// The List's room between its edge and its icons, matched after the longest name.
    fn list_side(metrics: &Metrics) -> i32 {
        metrics.padding * 3
    }

    /// The height of a List icon.
    fn list_icon_size(metrics: &Metrics) -> i32 {
        metrics.row_height - metrics.padding * 2
    }

    /// The width of the List's icon column: its widest icon or glyph, so every name starts in line.
    fn list_icon_column(&self, metrics: &Metrics) -> i32 {
        let size = Self::list_icon_size(metrics);
        self.ivars().items.borrow().iter().map(|item| item.glyph.as_ref().map_or(size, |glyph| glyph_size(glyph, size).0.max(size))).max().unwrap_or(0)
    }

    /// Where the List's names start: after the edge room, the icon column and a gap.
    fn list_label_x(&self, metrics: &Metrics) -> i32 {
        let column = self.list_icon_column(metrics);
        Self::list_side(metrics) + column + if column > 0 { metrics.padding * 2 } else { 0 }
    }

    /// Returns the area of the item in slot `slot`: (x, y, width, height).
    fn slot_rect(&self, slot: usize) -> (i32, i32, i32, i32) {
        let metrics = self.metrics();
        let slot = slot as i32;
        if self.is_rows() {
            let width = self.frame().size.width as i32;
            (metrics.padding, metrics.padding + slot * metrics.row_height, width - metrics.padding * 2, metrics.row_height)
        } else {
            let widths = self.tile_widths();
            let left = Self::bar_side(&metrics) + widths.iter().take(slot as usize).sum::<i32>();
            (left, 0, widths.get(slot as usize).copied().unwrap_or(0), Self::bar_tile(&metrics).2)
        }
    }

    /// Returns each Bar tile's width: room for the Dock icon, or for the glyph's own width.
    fn tile_widths(&self) -> Vec<i32> {
        let metrics = self.metrics();
        let (icon, tile_width, _) = Self::bar_tile(&metrics);
        self.ivars().items.borrow().iter().map(|item| item.glyph.as_ref().map_or(tile_width, |glyph| (glyph_size(glyph, icon).0 + BAR_TILE_ROOM).max(tile_width))).collect()
    }

    fn point_of(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    /// Returns the slot under a point along the layout, kept inside the list.
    fn slot_along(&self, point: NSPoint) -> usize {
        let metrics = self.metrics();
        let last = self.count().saturating_sub(1);
        if !self.is_rows() {
            let mut right = Self::bar_side(&metrics);
            return self.tile_widths().iter().position(|width| {
                right += width;
                point.x < f64::from(right)
            }).unwrap_or(last);
        }
        let slot = ((point.y - f64::from(metrics.padding)) / f64::from(metrics.row_height)).floor().max(0.0) as usize;
        slot.min(last)
    }

    /// Returns the item under a point, or None off the items.
    fn index_at(&self, point: NSPoint) -> Option<usize> {
        if self.count() == 0 {
            return None;
        }
        let slot = self.slot_along(point);
        let (x, y, width, height) = self.slot_rect(slot);
        let inside = point.x >= f64::from(x) && point.x < f64::from(x + width) && point.y >= f64::from(y) && point.y < f64::from(y + height);
        inside.then_some(slot)
    }

    fn set_hover(&self, hover: Option<usize>) {
        if self.ivars().hover.get() == hover {
            return;
        }
        self.ivars().hover.set(hover);
        // The Bar has no names on it, so the hovered app's name shows as a tooltip.
        if !self.is_rows() {
            let name = hover.and_then(|index| self.ivars().items.borrow().get(index).map(|item| NSString::from_str(&item.name)));
            self.setToolTip(name.as_deref());
        }
        self.setNeedsDisplay(true);
    }

    /// Ends a press: picks the app when the button comes up on the item it went down on.
    fn released(&self, event: &NSEvent, is_right: bool) {
        let press = self.ivars().press.take();
        let index = self.index_at(self.point_of(event));
        if let Some(index) = index.filter(|index| press == Some(*index)) {
            self.pick(index, is_right);
        }
    }

    /// Asks for an app's menu (its right-click one for a right click) and closes the Bar or List; the
    /// app opens it once the menu has closed.
    fn pick(&self, index: usize, is_right: bool) {
        let Some(id) = self.ivars().items.borrow().get(index).map(|item| item.bundle_id.clone()) else {
            return;
        };
        crate::app::on_panel_pick(id, is_right);
        if let Some(menu) = self.enclosingMenuItem().and_then(|item| unsafe { item.menu() }) {
            menu.cancelTracking();
        }
    }

    fn draw(&self) {
        let theme = theme_for(&self.effectiveAppearance());
        let metrics = self.metrics();
        let size = self.frame().size;
        if PAINTS_BACKGROUND.with(Cell::get) {
            canvas::round_rect(0, 0, size.width as i32, size.height as i32, 0.0, theme.surface);
        }
        let hover_fill = mix(theme.surface, theme.text, 0.09);
        let items = self.ivars().items.borrow().clone();
        if items.is_empty() {
            let (_, y, _, _) = self.slot_rect(0);
            canvas::text(self.list_label_x(&metrics), y + metrics.label_top, EMPTY_TEXT, &metrics.body, theme.muted, Align::Left);
            return;
        }
        for (index, item) in items.iter().enumerate() {
            let is_hover = self.ivars().hover.get() == Some(index);
            self.draw_item(item, self.slot_rect(index), is_hover, hover_fill, &metrics, &theme);
        }
    }

    fn draw_item(&self, item: &PanelItem, (x, y, width, height): (i32, i32, i32, i32), is_hover: bool, hover_fill: u32, metrics: &Metrics, theme: &crate::theme::Theme) {
        if is_hover {
            canvas::round_rect(x, y, width, height, metrics.hover_radius, hover_fill);
        }
        if self.is_rows() {
            let icon_size = Self::list_icon_size(metrics);
            let column = self.list_icon_column(metrics);
            draw_icon(item, (Self::list_side(metrics), y + (height - icon_size) / 2, column), icon_size, theme);
            let font = if is_hover { &metrics.strong } else { &metrics.body };
            canvas::text(self.list_label_x(metrics), canvas::text_top_for_middle(y + height / 2, font), &item.name, font, theme.text, Align::Left);
        } else {
            let icon_size = Self::bar_tile(metrics).0;
            draw_icon(item, (x, y + (height - icon_size) / 2, width), icon_size, theme);
        }
    }
}

/// Draws an item's icon `size` tall, centred in a box from `x` that is `room` wide: its menu bar glyph
/// (ink in the text colour, coloured parts in their own colour) when one was captured, else its Dock icon.
fn draw_icon(item: &PanelItem, (x, y, room): (i32, i32, i32), size: i32, theme: &crate::theme::Theme) {
    if let Some(glyph) = &item.glyph {
        let (width, height) = glyph_size(glyph, size);
        let (width, height) = if width > room { (room, (f64::from(height) * f64::from(room) / f64::from(width)).round() as i32) } else { (width, height) };
        let (left, top) = (x + (room - width) / 2, y + (size - height) / 2);
        canvas::image_in(left, top, width, height, &canvas::tinted(&glyph.ink, theme.text));
        if let Some(colour) = &glyph.colour {
            canvas::image_in(left, top, width, height, colour);
        }
        return;
    }
    let left = x + (room - size) / 2;
    match &item.icon {
        Some(icon) => canvas::image(left, y, size, icon),
        None => canvas::round_rect(left, y, size, size, 4.0, theme.button),
    }
}

/// Fills the menu with the Bar or the List of `items`, in one view item.
pub fn show_panel(menu: &NSMenu, items: Vec<PanelItem>, is_list: bool, font_points: u32) {
    menu.removeAllItems();
    let view = RevealView::create(items, is_list, font_points);
    let item = NSMenuItem::new(main_thread());
    item.setView(Some(&view));
    menu.addItem(&item);
}

fn panel_view(menu: &NSMenu) -> Option<Retained<RevealView>> {
    let view = menu.itemArray().iter().find_map(|item| item.view())?;
    view.downcast::<RevealView>().ok()
}

/// Paints the open Bar or List to a PNG as the Mac shows it, for checks.
pub fn capture_open_panel(menu: &NSMenu, path: &str) -> bool {
    let Some(view) = panel_view(menu) else {
        return false;
    };
    PAINTS_BACKGROUND.with(|cell| cell.set(true));
    let painted = crate::surface::capture_view(&view, path);
    PAINTS_BACKGROUND.with(|cell| cell.set(false));
    painted
}

/// Clicks the app in slot `index` of the open Bar or List, for checks.
pub fn pick_for_checks(menu: &NSMenu, index: usize) -> bool {
    panel_view(menu).is_some_and(|view| {
        view.pick(index, false);
        true
    })
}

/// Returns the apps in the open Bar or List, in their shown order, for checks.
pub fn shown_ids_for_checks(menu: &NSMenu) -> Vec<String> {
    panel_view(menu).map(|view| view.ivars().items.borrow().iter().map(|item| item.bundle_id.clone()).collect()).unwrap_or_default()
}

