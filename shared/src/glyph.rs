//! Turns a capture of one menu bar icon into a clean glyph mask, free of AppKit so it can be tested.
//!
//! The capture shows the icon on the menu bar's own background, which differs per Mac: light or dark,
//! tinted by the wallpaper, Retina or not. So the background is measured from the capture's border, and
//! each pixel's coverage is how far it stands out from that background. The result is drawn as a white
//! (or text coloured) template, the way the menu bar itself shows icons.

/// A captured image: width, height, and one luminance (0 to 1) per pixel, row by row from the top.
pub struct Capture<'a> {
    pub width: usize,
    pub height: usize,
    pub luminance: &'a [f32],
}

/// The glyph: its size in pixels, one coverage (0 to 255) per pixel, and where it sat in the capture.
#[derive(Debug, PartialEq, Eq)]
pub struct Glyph {
    pub width: usize,
    pub height: usize,
    pub coverage: Vec<u8>,
    pub left: usize,
    pub top: usize,
}

/// Differences below this are background noise (the bar's blur and tint), not the icon.
const NOISE: f32 = 0.06;
/// Coverage below this counts as empty when trimming the margins.
const TRIM_BELOW: u8 = 24;

/// Returns the background's luminance: the median of the capture's border pixels.
pub fn background(capture: &Capture) -> f32 {
    let (width, height) = (capture.width, capture.height);
    let mut border: Vec<f32> = (0..width).flat_map(|x| [capture.luminance[x], capture.luminance[(height - 1) * width + x]]).collect();
    border.extend((0..height).flat_map(|y| [capture.luminance[y * width], capture.luminance[y * width + width - 1]]));
    border.sort_by(|a, b| a.total_cmp(b));
    border.get(border.len() / 2).copied().unwrap_or(0.0)
}

/// Returns the glyph in a capture, trimmed to its ink, or None when the capture holds nothing that
/// stands out (an empty spot, or a size too small to read).
pub fn extract(capture: &Capture) -> Option<Glyph> {
    let (width, height) = (capture.width, capture.height);
    if width < 3 || height < 3 || capture.luminance.len() != width * height {
        return None;
    }
    let ground = background(capture);
    // The icon's own strongest stroke is full ink, and every pixel scales against it, so strokes keep
    // their full weight and edges their anti-aliasing on any bar, light or dark.
    let peak = capture.luminance.iter().map(|value| (value - ground).abs()).fold(0.0_f32, f32::max);
    if peak <= NOISE {
        return None;
    }
    let coverage: Vec<u8> = capture.luminance.iter().map(|value| ((((value - ground).abs() - NOISE) / (peak - NOISE)).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let is_ink = |x: usize, y: usize| coverage[y * width + x] >= TRIM_BELOW;
    let columns: Vec<usize> = (0..width).filter(|x| (0..height).any(|y| is_ink(*x, y))).collect();
    let rows: Vec<usize> = (0..height).filter(|y| (0..width).any(|x| is_ink(x, *y))).collect();
    let (left, right) = (*columns.first()?, *columns.last()?);
    let (top, bottom) = (*rows.first()?, *rows.last()?);
    let (glyph_width, glyph_height) = (right - left + 1, bottom - top + 1);
    let trimmed = (top..=bottom).flat_map(|y| coverage[y * width + left..=y * width + right].to_vec()).collect();
    Some(Glyph { width: glyph_width, height: glyph_height, coverage: trimmed, left, top })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 6x4 capture with `ink` at (2, 1) and (3, 2) on a `ground` background.
    fn capture_with(ground: f32, ink: f32) -> Vec<f32> {
        let mut pixels = vec![ground; 24];
        pixels[6 + 2] = ink;
        pixels[12 + 3] = ink;
        pixels
    }

    #[test]
    fn white_icon_on_a_dark_bar_is_found_and_trimmed() {
        let pixels = capture_with(0.12, 0.95);
        let glyph = extract(&Capture { width: 6, height: 4, luminance: &pixels }).unwrap();
        assert_eq!((glyph.width, glyph.height, glyph.left, glyph.top), (2, 2, 2, 1));
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
    }

    #[test]
    fn black_icon_on_a_light_bar_is_found_the_same_way() {
        let pixels = capture_with(0.9, 0.05);
        let glyph = extract(&Capture { width: 6, height: 4, luminance: &pixels }).unwrap();
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
    }

    #[test]
    fn tinted_background_noise_is_not_ink() {
        let mut pixels = vec![0.5; 24];
        pixels[7] = 0.53;
        assert_eq!(extract(&Capture { width: 6, height: 4, luminance: &pixels }), None);
    }

    #[test]
    fn faint_icons_still_reach_full_ink() {
        let pixels = capture_with(0.3, 0.55);
        let glyph = extract(&Capture { width: 6, height: 4, luminance: &pixels }).unwrap();
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
    }

    #[test]
    fn soft_edges_keep_partial_coverage() {
        let mut pixels = capture_with(0.1, 0.95);
        pixels[6 + 3] = 0.3;
        let glyph = extract(&Capture { width: 6, height: 4, luminance: &pixels }).unwrap();
        let partial = glyph.coverage[1];
        assert!(partial > 0 && partial < 255, "{partial}");
    }

    #[test]
    fn bad_sizes_give_nothing() {
        assert_eq!(extract(&Capture { width: 2, height: 2, luminance: &[0.0; 4] }), None);
        assert_eq!(extract(&Capture { width: 4, height: 4, luminance: &[0.0; 3] }), None);
    }
}
