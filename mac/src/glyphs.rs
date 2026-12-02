//! The tucked away apps' own menu bar icons, for the Bar and the List.
//!
//! macOS draws every app's menu bar icon itself, so the only way to show the real icon is to capture
//! that small spot of the menu bar while the icon is on it. That needs the Screen Recording permission,
//! which each user grants (or not) themselves; without it, or before an icon was ever seen, the Bar and
//! the List use the app's Dock icon instead.
//!
//! Captures happen only while an icon is out: at launch before the hide starts, and just before an app
//! is newly tucked away, when it comes out to be opened, and whenever it is on the bar as a menu opens.
//! Each icon is split (see `minibar_shared::glyph`) into its monochrome ink, drawn in the text colour,
//! and the parts with a colour of their own, drawn as they are, and cached on disk so it survives
//! restarts.

use crate::apps::all_menu_bar_item_rects;
use minibar_shared::glyph::{extract, Capture};
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, AnyThread};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSColorSpace, NSDeviceRGBColorSpace, NSImage};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::path::PathBuf;

/// If a capture never answers (say, the permission was just revoked), the hide waits no longer than this.
const CAPTURE_WAIT_SECONDS: u64 = 2;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRetain(object: *const c_void) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

// Linked so SCScreenshotManager is there to look up by name.
#[link(name = "ScreenCaptureKit", kind = "framework")]
extern "C" {}

/// A CGImage, only ever passed around by pointer.
#[repr(C)]
pub struct CgImage {
    _private: [u8; 0],
}

// SAFETY: a CGImageRef is a pointer to the CGImage struct, which is how the runtime encodes it.
unsafe impl RefEncode for CgImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// A wait for captures: how many are still out, and what runs when they are all back.
struct Wait {
    remaining: usize,
    then: Box<dyn FnOnce()>,
}

thread_local! {
    static GLYPHS: RefCell<HashMap<String, MenuGlyph>> = RefCell::new(HashMap::new());
    static WAITS: RefCell<HashMap<u64, Wait>> = RefCell::new(HashMap::new());
    static NEXT_WAIT: RefCell<u64> = const { RefCell::new(0) };
}

/// An app's menu bar icon: the monochrome ink, drawn in the text colour, and the parts that keep a
/// colour of their own (a green battery, a red dot), drawn over it as they are.
#[derive(Clone)]
pub struct MenuGlyph {
    pub ink: Retained<NSImage>,
    pub colour: Option<Retained<NSImage>>,
}

impl MenuGlyph {
    pub fn size(&self) -> NSSize {
        self.ink.size()
    }
}

/// Returns true when the user allowed Screen Recording for Mini Bar.
pub fn has_screen_access() -> bool {
    // SAFETY: no arguments.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Shows macOS's Screen Recording prompt for Mini Bar (only the first time; after that the user
/// switches it on in System Settings).
pub fn ask_for_screen_access() {
    // SAFETY: no arguments.
    unsafe { CGRequestScreenCaptureAccess() };
}

fn cache_folder() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Library/Caches/MiniBar/glyphs")
}

/// Bundle ids are dots and letters, but a file name must never carry a slash.
fn file_for(bundle_id: &str) -> PathBuf {
    cache_folder().join(format!("{}.png", bundle_id.replace(['/', ':'], "_")))
}

/// The colour layer sits next to the ink, and only exists while the icon has colour.
fn colour_file_for(bundle_id: &str) -> PathBuf {
    file_for(bundle_id).with_extension("colour.png")
}

/// Returns an app's icon as captured from the menu bar, from memory or the disk cache.
pub fn glyph_for(bundle_id: &str) -> Option<MenuGlyph> {
    if let Some(image) = GLYPHS.with(|glyphs| glyphs.borrow().get(bundle_id).cloned()) {
        return Some(image);
    }
    let image = load(bundle_id)?;
    GLYPHS.with(|glyphs| glyphs.borrow_mut().insert(bundle_id.to_string(), image.clone()));
    Some(image)
}

/// Reads a cached glyph. Its size in points is stored in the file name's neighbour, as PNGs carry pixels.
fn load(bundle_id: &str) -> Option<MenuGlyph> {
    let path = file_for(bundle_id);
    let size_text = std::fs::read_to_string(path.with_extension("size")).ok()?;
    let (width, height) = size_text.trim().split_once('x')?;
    let size = NSSize::new(width.parse().ok()?, height.parse().ok()?);
    let open = |path: PathBuf| {
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&path.to_string_lossy()))?;
        image.setSize(size);
        Some(image)
    };
    let ink = open(path)?;
    ink.setTemplate(true);
    Some(MenuGlyph { ink, colour: open(colour_file_for(bundle_id)) })
}

fn write_png(bitmap: &NSBitmapImageRep, path: &std::path::Path) {
    // SAFETY: an empty dictionary is valid for the PNG options.
    if let Some(data) = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) } {
        data.writeToFile_atomically(&NSString::from_str(&path.to_string_lossy()), true);
    }
}

fn save(bundle_id: &str, layers: &GlyphLayers) {
    let path = file_for(bundle_id);
    if std::fs::create_dir_all(cache_folder()).is_err() {
        return;
    }
    write_png(&layers.ink, &path);
    match &layers.colour {
        Some(colour) => write_png(colour, &colour_file_for(bundle_id)),
        // The icon lost its colour (a battery no longer full): the old colour layer must not come back.
        None => {
            let _ = std::fs::remove_file(colour_file_for(bundle_id));
        }
    }
    let _ = std::fs::write(path.with_extension("size"), format!("{}x{}", layers.size.width, layers.size.height));
}

/// The share of an icon's width another must cover before it counts as on top of it; neighbours touch
/// by a point or two at their edges.
const COVERED_SHARE: f64 = 0.3;

/// Returns true when icon spot `b` covers a real part of icon spot `a` along the bar.
fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    let shared = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
    let same_row = a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    same_row && shared > a.2.min(b.2) * COVERED_SHARE
}

/// Returns the spots of `ids` whose icons are really drawn on the bar now. A hidden icon keeps reporting
/// its old spot, which may be empty or sit on top of a shown one, so the apps Mini Bar is hiding
/// (`hidden`) are never captured and never counted. A shown icon whose spot overlaps another shown one
/// was folded away by macOS for lack of room, and is skipped too, so a wrong icon is never cached.
pub fn drawn_spots(ids: &[String], hidden: &BTreeSet<String>) -> Vec<(String, (f64, f64, f64, f64))> {
    let shown: Vec<(String, (f64, f64, f64, f64))> = all_menu_bar_item_rects().into_iter().filter(|(id, _)| !hidden.contains(id)).collect();
    shown.iter().filter(|(id, rect)| ids.contains(id) && !shown.iter().any(|(other, other_rect)| other != id && overlaps(*rect, *other_rect))).cloned().collect()
}

/// Captures the icons of `ids` that are on the bar now (none of `hidden`, the apps the live hide keeps
/// away), then runs `then`. It runs at once when there is nothing to capture or no permission, and after
/// `CAPTURE_WAIT_SECONDS` at the latest.
pub fn capture_then(ids: &[String], hidden: &BTreeSet<String>, then: Box<dyn FnOnce()>) {
    let spots = if has_screen_access() && !ids.is_empty() { drawn_spots(ids, hidden) } else { Vec::new() };
    let Some(class) = AnyClass::get(c"SCScreenshotManager").filter(|_| !spots.is_empty()) else {
        then();
        return;
    };
    let token = NEXT_WAIT.with(|next| {
        let mut next = next.borrow_mut();
        *next += 1;
        *next
    });
    WAITS.with(|waits| waits.borrow_mut().insert(token, Wait { remaining: spots.len(), then }));
    for (id, (x, y, width, height)) in spots {
        let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        let handler = block2::RcBlock::new(move |image: *const CgImage, _error: *mut AnyObject| {
            // The image only lives for this call, so it is kept until the main thread has read it.
            // SAFETY: a non-null CGImage may be retained; it is released in `on_captured`.
            let kept = if image.is_null() { 0 } else { (unsafe { CFRetain(image.cast()) }) as usize };
            let id = id.clone();
            dispatch2::DispatchQueue::main().exec_async(move || on_captured(token, &id, kept, (width, height)));
        });
        // SAFETY: SCScreenshotManager answers captureImageInRect:completionHandler: (macOS 15.2 and
        // later, below Mini Bar's minimum), with a CGRect and a block taking a CGImage and an NSError.
        let _: () = unsafe { msg_send![class, captureImageInRect: rect, completionHandler: &*handler] };
    }
    // A timer on the main queue, so no thread is started (and kept asleep) for every capture.
    let deadline = dispatch2::DispatchTime::try_from(std::time::Duration::from_secs(CAPTURE_WAIT_SECONDS)).unwrap_or(dispatch2::DispatchTime::NOW);
    let _ = dispatch2::DispatchQueue::main().after(deadline, move || finish_wait(token, true));
}

/// One capture came back: keeps its glyph, and runs the wait's follow-up once all are back.
fn on_captured(token: u64, bundle_id: &str, image: usize, points: (f64, f64)) {
    if image != 0 {
        if let Some(layers) = glyph_bitmap(image as *const CgImage, points) {
            let image_of = |bitmap: &NSBitmapImageRep| {
                let image = NSImage::initWithSize(NSImage::alloc(), layers.size);
                image.addRepresentation(bitmap);
                image
            };
            let ink = image_of(&layers.ink);
            ink.setTemplate(true);
            let glyph = MenuGlyph { ink, colour: layers.colour.as_deref().map(image_of) };
            save(bundle_id, &layers);
            GLYPHS.with(|glyphs| glyphs.borrow_mut().insert(bundle_id.to_string(), glyph));
        }
        // SAFETY: retained in the capture's handler.
        unsafe { CFRelease(image as *const c_void) };
    }
    finish_wait(token, false);
}

/// Counts one capture back, or gives up waiting; either way the follow-up runs exactly once.
fn finish_wait(token: u64, is_timeout: bool) {
    let then = WAITS.with(|waits| {
        let mut waits = waits.borrow_mut();
        let wait = waits.get_mut(&token)?;
        wait.remaining = wait.remaining.saturating_sub(1);
        (is_timeout || wait.remaining == 0).then(|| waits.remove(&token)).flatten().map(|wait| wait.then)
    });
    if let Some(then) = then {
        then();
    }
}

/// A captured icon as bitmaps: the monochrome ink in white with the coverage as alpha, the coloured
/// parts in their own colour (None when the icon has none), and the size in points.
pub struct GlyphLayers {
    pub ink: Retained<NSBitmapImageRep>,
    pub colour: Option<Retained<NSBitmapImageRep>>,
    pub size: NSSize,
}

/// Reads a captured icon and finds its glyph against the bar's background, in points (the capture may
/// be Retina).
fn glyph_bitmap(image: *const CgImage, points: (f64, f64)) -> Option<GlyphLayers> {
    // SAFETY: the image is a live CGImage, retained by the caller.
    let source: Option<Retained<NSBitmapImageRep>> = unsafe { msg_send![NSBitmapImageRep::alloc(), initWithCGImage: image] };
    // Reading and writing each pixel makes a few colour objects that wait for a pool; this one frees them
    // per icon, so a batch of captures does not pile them up (about 0.5 MB an icon).
    objc2::rc::autoreleasepool(|_| glyph_from_bitmap(&*source?, points))
}

/// Makes an empty RGBA bitmap `width` by `height` pixels.
fn blank_bitmap(width: usize, height: usize) -> Option<Retained<NSBitmapImageRep>> {
    // SAFETY: standard bitmap creation with a nil buffer, so AppKit owns the pixels.
    unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }
}

/// Finds the glyph in a captured bitmap that covers `points_wide` points; see `glyph_bitmap`.
pub fn glyph_from_bitmap(source: &NSBitmapImageRep, (points_wide, _): (f64, f64)) -> Option<GlyphLayers> {
    let (width, height) = (source.pixelsWide().max(0) as usize, source.pixelsHigh().max(0) as usize);
    let srgb = NSColorSpace::sRGBColorSpace();
    let rgb: Vec<[f32; 3]> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            source
                .colorAtX_y(x as isize, y as isize)
                .and_then(|color| color.colorUsingColorSpace(&srgb))
                .map_or([0.0; 3], |color| [color.redComponent() as f32, color.greenComponent() as f32, color.blueComponent() as f32])
        })
        .collect();
    let glyph = extract(&Capture { width, height, rgb: &rgb })?;
    let scale = (width as f64 / points_wide.max(1.0)).max(1.0);
    let size = NSSize::new(glyph.width as f64 / scale, glyph.height as f64 / scale);
    let ink = blank_bitmap(glyph.width, glyph.height)?;
    let colour = if glyph.has_colour() { Some(blank_bitmap(glyph.width, glyph.height)?) } else { None };
    for y in 0..glyph.height {
        for x in 0..glyph.width {
            let index = y * glyph.width + x;
            let alpha = f64::from(glyph.coverage[index]) / 255.0;
            // Each pixel goes to exactly one layer, so the two never draw over each other.
            let (ink_alpha, painted) = match glyph.colour[index] {
                Some(rgb) => (0.0, Some(rgb.map(|channel| f64::from(channel) / 255.0))),
                None => (alpha, None),
            };
            ink.setColor_atX_y(&NSColor::colorWithDeviceRed_green_blue_alpha(1.0, 1.0, 1.0, ink_alpha), x as isize, y as isize);
            if let Some(colour) = &colour {
                let [red, green, blue] = painted.unwrap_or([0.0; 3]);
                let colour_alpha = if painted.is_some() { alpha } else { 0.0 };
                colour.setColor_atX_y(&NSColor::colorWithDeviceRed_green_blue_alpha(red, green, blue, colour_alpha), x as isize, y as isize);
            }
        }
    }
    ink.setSize(size);
    if let Some(colour) = &colour {
        colour.setSize(size);
    }
    Some(GlyphLayers { ink, colour, size })
}
