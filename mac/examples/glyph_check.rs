//! Checks glyph capture on this Mac without the app: finds each app's menu bar icon through
//! Accessibility, captures that spot with screencapture (the terminal's own Screen Recording grant),
//! and writes the glyph Mini Bar would draw (white ink, coloured parts kept). Usage:
//! cargo run -p minibar-mac --example glyph_check -- <out folder> <bundle id>...

#[cfg(target_os = "macos")]
fn main() {
    use objc2::AnyThread;
    use objc2_foundation::NSCopying;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use objc2_foundation::{NSData, NSDictionary, NSString};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, ids) = args.split_first().expect("usage: <out folder> <bundle id>...");
    // The apps the running Mini Bar hides now, from its saved choices.
    let hidden = minibar_shared::settings::Settings::load().sections.keys().cloned().collect();
    let drawn = minibar_mac::glyphs::drawn_spots(ids, &hidden);
    for id in ids {
        let Some((_, (x, y, width, height))) = drawn.iter().find(|(drawn_id, _)| drawn_id == id).cloned() else {
            println!("{id}: not drawn on the bar now (hidden, folded away, or no Accessibility), skipped");
            continue;
        };
        let shot = format!("{folder}/{id}_capture.png");
        let rect = format!("{x},{y},{width},{height}");
        let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-R", &rect, &shot]).status();
        let data = NSData::dataWithContentsOfFile(&NSString::from_str(&shot)).expect("capture");
        let source = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data).expect("bitmap");
        match minibar_mac::glyphs::glyph_from_bitmap(&source, (width, height)) {
            Some(layers) => {
                let glyph = &layers.ink;
                let size = layers.size;
                // SAFETY: an empty dictionary is valid for the PNG options.
                let png = unsafe { glyph.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.expect("png");
                png.writeToFile_atomically(&NSString::from_str(&format!("{folder}/{id}_glyph.png")), true);
                // A preview on a dark grey ground, as the Bar draws it in dark mode: ink in white, the
                // coloured parts in their own colour.
                let preview = glyph.copy();
                for y in 0..glyph.pixelsHigh() {
                    for x in 0..glyph.pixelsWide() {
                        let ink = glyph.colorAtX_y(x, y).map_or(0.0, |color| color.alphaComponent());
                        let painted = layers.colour.as_ref().and_then(|colour| colour.colorAtX_y(x, y)).filter(|color| color.alphaComponent() > 0.0);
                        let ground = 0.16;
                        let (red, green, blue) = match painted {
                            Some(color) => {
                                let alpha = color.alphaComponent();
                                (ground + (color.redComponent() - ground) * alpha, ground + (color.greenComponent() - ground) * alpha, ground + (color.blueComponent() - ground) * alpha)
                            }
                            None => (ground + (1.0 - ground) * ink, ground + (1.0 - ground) * ink, ground + (1.0 - ground) * ink),
                        };
                        preview.setColor_atX_y(&objc2_app_kit::NSColor::colorWithDeviceRed_green_blue_alpha(red, green, blue, 1.0), x, y);
                    }
                }
                // SAFETY: as above.
                let png = unsafe { preview.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.expect("png");
                png.writeToFile_atomically(&NSString::from_str(&format!("{folder}/{id}_preview.png")), true);
                let coloured = if layers.colour.is_some() { ", keeps colour" } else { "" };
                println!("{id}: icon at {rect}, glyph {} x {} px, {:.0} x {:.0} pt{coloured}", glyph.pixelsWide(), glyph.pixelsHigh(), size.width, size.height);
            }
            None => println!("{id}: icon at {rect}, no glyph found"),
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
