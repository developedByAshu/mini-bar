//! Draws the app icon from the shared fridge geometry and saves shared/assets/minibar.png (1024 px), as
//! Juice Bar's make_icon does for its glass. Usage: cargo run -p minibar-mac --example make_icon

#[cfg(target_os = "macos")]
fn main() {
    use minibar_shared::icon::fridge::BOX;
    use objc2::AnyThread;
    use objc2_app_kit::{NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGradient, NSGraphicsContext};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    const SIZE: f64 = 1024.0;
    // Apple's icon grid: the tile fills 824 of 1024 px, with a 185 px corner.
    const TILE: f64 = 824.0;
    const CORNER: f64 = 185.0;
    const GLYPH_SIZE: f64 = 600.0;

    let rgb = |red: f64, green: f64, blue: f64| NSColor::colorWithSRGBRed_green_blue_alpha(red / 255.0, green / 255.0, blue / 255.0, 1.0);
    // SAFETY: standard bitmap creation with a nil buffer, so AppKit owns the pixels.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            SIZE as isize,
            SIZE as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }
    .expect("bitmap");
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap).expect("context");
    NSGraphicsContext::setCurrentContext(Some(&context));

    // An icy blue tile, lighter at the top, so the fridge reads as cold.
    let margin = (SIZE - TILE) / 2.0;
    let tile = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(NSRect::new(NSPoint::new(margin, margin), NSSize::new(TILE, TILE)), CORNER, CORNER);
    let gradient = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &rgb(110.0, 212.0, 255.0), &rgb(40.0, 110.0, 230.0)).expect("gradient");
    gradient.drawInBezierPath_angle(&tile, -90.0);

    // The same closed fridge as the menu bar icon, in white, centred on the tile.
    let size = GLYPH_SIZE * BOX.0.max(BOX.1) / BOX.0;
    let origin = (SIZE - size) / 2.0;
    NSColor::whiteColor().setStroke();
    minibar_mac::canvas::fridge_paths(origin, origin, size, false, false).iter().for_each(|path| path.stroke());

    NSGraphicsContext::setCurrentContext(None);
    let no_options = NSDictionary::new();
    // SAFETY: an empty dictionary is valid for the PNG options.
    let data = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &no_options) }.expect("png");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../shared/assets/minibar.png");
    data.writeToFile_atomically(&NSString::from_str(path), true);
    println!("wrote {path}");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
