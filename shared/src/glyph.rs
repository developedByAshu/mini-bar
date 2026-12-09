//! Turns a capture of one menu bar icon into a clean glyph, free of AppKit so it can be tested.
//!
//! The capture shows the icon on the menu bar's own background, which differs per Mac: light or dark,
//! tinted by the wallpaper, Retina or not. So the background is measured from the capture's border, and
//! each pixel's coverage is how far it stands out from that background.
//!
//! Most icons are monochrome: white on a dark bar, black on a light one. Those parts are drawn in the
//! text colour, the way the menu bar itself shows them. Some apps colour their icon to say something
//! (a battery icon turns green when full, a recorder shows a red dot), so a part with a clear colour of
//! its own keeps that colour, separated from the bar's background behind it. Nothing here knows any
//! app: the same rule holds for every icon.

/// A captured image: width, height, and one sRGB colour (each channel 0 to 1) per pixel, row by row
/// from the top.
pub struct Capture<'a> {
    pub width: usize,
    pub height: usize,
    pub rgb: &'a [[f32; 3]],
}

/// The glyph: its size in pixels, one coverage (0 to 255) per pixel, where it sat in the capture, and
/// per pixel the icon's own colour where it has one (None draws in the text colour).
#[derive(Debug, PartialEq, Eq)]
pub struct Glyph {
    pub width: usize,
    pub height: usize,
    pub coverage: Vec<u8>,
    pub colour: Vec<Option<[u8; 3]>>,
    pub left: usize,
    pub top: usize,
}

impl Glyph {
    /// Returns true when some part of the icon keeps a colour of its own.
    pub fn has_colour(&self) -> bool {
        self.colour.iter().any(Option::is_some)
    }
}

/// Differences below this are background noise (the bar's blur and tint), not the icon.
const NOISE: f32 = 0.06;
/// Coverage below this counts as empty when trimming the margins.
const TRIM_BELOW: u8 = 24;
/// An ink colour whose strongest and weakest channels differ by at least this is a real colour; below
/// it, the ink is white, black or grey and follows the text colour.
const COLOURFUL: f32 = 0.25;
/// A pixel this solid (0 to 1) shows its ink colour reliably. A fainter edge pixel is mostly
/// background, so it takes the colour of the solid ink next to it instead.
const SOLID: f32 = 0.5;
/// The share of the way from the bar to pure white or black that counts as full ink.
const FULL_SHARE: f32 = 0.9;
/// How far (in pixels) an edge pixel looks for solid ink to take its colour from.
const EDGE_REACH: usize = 2;

fn luminance([red, green, blue]: [f32; 3]) -> f32 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(|a, b| a.total_cmp(b));
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// Returns the background's colour: per channel, the median of the capture's border pixels.
pub fn background(capture: &Capture) -> [f32; 3] {
    let (width, height) = (capture.width, capture.height);
    let mut border: Vec<[f32; 3]> = (0..width).flat_map(|x| [capture.rgb[x], capture.rgb[(height - 1) * width + x]]).collect();
    border.extend((0..height).flat_map(|y| [capture.rgb[y * width], capture.rgb[y * width + width - 1]]));
    [0, 1, 2].map(|channel| median(border.iter().map(|pixel| pixel[channel]).collect()))
}

/// How far a pixel stands out from the background: by brightness, or by colour when a coloured stroke
/// is about as bright as the bar behind it.
fn difference(pixel: [f32; 3], ground: [f32; 3]) -> f32 {
    let by_channel = (0..3).map(|channel| (pixel[channel] - ground[channel]).abs()).fold(0.0_f32, f32::max);
    (luminance(pixel) - luminance(ground)).abs().max(by_channel)
}

/// Returns the colour the icon painted at a pixel: the capture is `alpha` of the ink over the
/// background, so the background's share is taken back out.
fn ink_colour(pixel: [f32; 3], ground: [f32; 3], alpha: f32) -> [f32; 3] {
    [0, 1, 2].map(|channel| (ground[channel] + (pixel[channel] - ground[channel]) / alpha.max(1e-3)).clamp(0.0, 1.0))
}

fn is_colourful(ink: [f32; 3]) -> bool {
    let (high, low) = ink.iter().fold((0.0_f32, 1.0_f32), |(high, low), value| (high.max(*value), low.min(*value)));
    high - low >= COLOURFUL
}

fn to_bytes(ink: [f32; 3]) -> [u8; 3] {
    ink.map(|value| (value * 255.0).round() as u8)
}

/// Returns the glyph in a capture, trimmed to its ink, or None when the capture holds nothing that
/// stands out (an empty spot, or a size too small to read).
pub fn extract(capture: &Capture) -> Option<Glyph> {
    let (width, height) = (capture.width, capture.height);
    if width < 3 || height < 3 || capture.rgb.len() != width * height {
        return None;
    }
    let ground = background(capture);
    let differences: Vec<f32> = capture.rgb.iter().map(|pixel| difference(*pixel, ground)).collect();
    let peak = differences.iter().copied().fold(0.0_f32, f32::max);
    if peak <= NOISE {
        return None;
    }
    // Full ink is the bar's own opposite pole: pure white on a dark bar, pure black on a light one,
    // which is how a normal menu bar icon is drawn. A dim icon (an app saying "off" by fading its
    // icon) is therefore kept dim, and a bright one stays bright. The pole follows the direction the
    // strongest stroke stands out in, so a tinted or mid-grey bar still works.
    let strongest = differences.iter().enumerate().fold(0, |best, (index, value)| if *value > differences[best] { index } else { best });
    let pole = if luminance(capture.rgb[strongest]) >= luminance(ground) { [1.0; 3] } else { [0.0; 3] };
    // Real icons are rarely pure white or black, so 90% of the way to the pole already counts as full ink.
    let full = (difference(pole, ground) * FULL_SHARE).max(NOISE * 2.0);
    let alphas: Vec<f32> = differences.iter().map(|value| ((value - NOISE) / (full - NOISE)).clamp(0.0, 1.0)).collect();
    // A solid pixel with a clear colour is that colour, exactly as the bar shows it. It is often less
    // bright than a white outline beside it, which is a different colour, not a fainter stroke, so it
    // is drawn at full strength rather than scaled against the outline.
    let solid_colour: Vec<Option<[f32; 3]>> = (0..width * height)
        .map(|index| {
            let pixel = capture.rgb[index];
            let is_solid = alphas[index] >= SOLID;
            (is_solid && is_colourful(ink_colour(pixel, ground, alphas[index])) && is_colourful(pixel)).then_some(pixel)
        })
        .collect();
    let coverage: Vec<u8> = alphas.iter().zip(&solid_colour).map(|(alpha, colour)| if colour.is_some() { 255 } else { (alpha * 255.0).round() as u8 }).collect();
    let is_ink = |x: usize, y: usize| coverage[y * width + x] >= TRIM_BELOW;
    let columns: Vec<usize> = (0..width).filter(|x| (0..height).any(|y| is_ink(*x, y))).collect();
    let rows: Vec<usize> = (0..height).filter(|y| (0..width).any(|x| is_ink(x, *y))).collect();
    let (left, right) = (*columns.first()?, *columns.last()?);
    let (top, bottom) = (*rows.first()?, *rows.last()?);
    let (glyph_width, glyph_height) = (right - left + 1, bottom - top + 1);
    let colour_at = |x: usize, y: usize| -> Option<[u8; 3]> {
        let index = y * width + x;
        if coverage[index] == 0 {
            return None;
        }
        if alphas[index] >= SOLID {
            return solid_colour[index].map(to_bytes);
        }
        // An edge pixel: the nearest solid ink decides, so a green stroke keeps green edges and a white
        // one white edges.
        let (from_x, to_x) = (x.saturating_sub(EDGE_REACH), (x + EDGE_REACH).min(width - 1));
        let (from_y, to_y) = (y.saturating_sub(EDGE_REACH), (y + EDGE_REACH).min(height - 1));
        (from_y..=to_y)
            .flat_map(|other_y| (from_x..=to_x).map(move |other_x| (other_x, other_y)))
            .filter(|(other_x, other_y)| alphas[other_y * width + other_x] >= SOLID)
            .min_by_key(|(other_x, other_y)| other_x.abs_diff(x).pow(2) + other_y.abs_diff(y).pow(2))
            .and_then(|(other_x, other_y)| solid_colour[other_y * width + other_x])
            .map(to_bytes)
    };
    let cells: Vec<(usize, usize)> = (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y))).collect();
    let trimmed = cells.iter().map(|(x, y)| coverage[y * width + x]).collect();
    let colour = cells.iter().map(|(x, y)| colour_at(*x, *y)).collect();
    Some(Glyph { width: glyph_width, height: glyph_height, coverage: trimmed, colour, left, top })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(value: f32) -> [f32; 3] {
        [value; 3]
    }

    /// A 6x4 capture with `ink` at (2, 1) and (3, 2) on a `ground` background.
    fn capture_with(ground: [f32; 3], ink: [f32; 3]) -> Vec<[f32; 3]> {
        let mut pixels = vec![ground; 24];
        pixels[6 + 2] = ink;
        pixels[12 + 3] = ink;
        pixels
    }

    fn extract_from(pixels: &[[f32; 3]], width: usize, height: usize) -> Option<Glyph> {
        extract(&Capture { width, height, rgb: pixels })
    }

    #[test]
    fn white_icon_on_a_dark_bar_is_found_and_trimmed() {
        let glyph = extract_from(&capture_with(grey(0.12), grey(0.95)), 6, 4).unwrap();
        assert_eq!((glyph.width, glyph.height, glyph.left, glyph.top), (2, 2, 2, 1));
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
        assert!(!glyph.has_colour());
    }

    #[test]
    fn black_icon_on_a_light_bar_is_found_the_same_way() {
        let glyph = extract_from(&capture_with(grey(0.9), grey(0.05)), 6, 4).unwrap();
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
        assert!(!glyph.has_colour());
    }

    #[test]
    fn tinted_background_noise_is_not_ink() {
        let mut pixels = vec![grey(0.5); 24];
        pixels[7] = grey(0.53);
        assert_eq!(extract_from(&pixels, 6, 4), None);
    }

    #[test]
    fn a_dim_icon_stays_dim_and_a_bright_one_stays_bright() {
        let dim = extract_from(&capture_with(grey(0.12), grey(0.45)), 6, 4).unwrap();
        let bright = extract_from(&capture_with(grey(0.12), grey(0.95)), 6, 4).unwrap();
        assert!(dim.coverage[0] > 60 && dim.coverage[0] < 170, "{}", dim.coverage[0]);
        assert_eq!(bright.coverage[0], 255);
    }

    #[test]
    fn a_dim_icon_on_a_light_bar_stays_dim() {
        let dim = extract_from(&capture_with(grey(0.9), grey(0.5)), 6, 4).unwrap();
        assert!(dim.coverage[0] > 60 && dim.coverage[0] < 170, "{}", dim.coverage[0]);
    }

    #[test]
    fn soft_edges_keep_partial_coverage() {
        let mut pixels = capture_with(grey(0.1), grey(0.95));
        pixels[6 + 3] = grey(0.3);
        let glyph = extract_from(&pixels, 6, 4).unwrap();
        let partial = glyph.coverage[1];
        assert!(partial > 0 && partial < 255, "{partial}");
        assert_eq!(glyph.colour[1], None);
    }

    #[test]
    fn bad_sizes_give_nothing() {
        assert_eq!(extract_from(&[[0.0; 3]; 4], 2, 2), None);
        assert_eq!(extract_from(&[[0.0; 3]; 3], 4, 4), None);
    }

    #[test]
    fn a_green_icon_keeps_its_green() {
        let green = [0.2, 0.78, 0.35];
        let glyph = extract_from(&capture_with(grey(0.12), green), 6, 4).unwrap();
        assert_eq!(glyph.colour, vec![Some(to_bytes(green)), None, None, Some(to_bytes(green))]);
    }

    #[test]
    fn a_red_icon_keeps_its_red_on_a_light_bar_too() {
        let red = [0.95, 0.2, 0.2];
        let glyph = extract_from(&capture_with(grey(0.9), red), 6, 4).unwrap();
        assert_eq!(glyph.colour[0], Some(to_bytes(red)));
    }

    #[test]
    fn a_colour_as_bright_as_the_bar_is_still_found() {
        // Mid green on a mid grey bar: almost the same brightness, clearly a different colour.
        let green = [0.1, 0.62, 0.1];
        let ground = grey(0.47);
        assert!((luminance(green) - luminance(ground)).abs() < NOISE);
        let glyph = extract_from(&capture_with(ground, green), 6, 4).unwrap();
        assert_eq!(glyph.coverage, vec![255, 0, 0, 255]);
        assert!(glyph.colour[0].is_some());
    }

    #[test]
    fn a_white_icon_on_a_tinted_bar_stays_white() {
        // The wallpaper tints the bar blue; the white stroke is not blue for that.
        let glyph = extract_from(&capture_with([0.12, 0.16, 0.3], grey(0.96)), 6, 4).unwrap();
        assert!(!glyph.has_colour());
    }

    #[test]
    fn a_soft_green_edge_takes_the_stroke_colour() {
        let green = [0.2, 0.8, 0.3];
        let ground = grey(0.1);
        let mut pixels = capture_with(ground, green);
        // A third of the green stroke over the bar, next to the solid green pixels.
        pixels[6 + 3] = [0, 1, 2].map(|channel| ground[channel] + (green[channel] - ground[channel]) * 0.33);
        let glyph = extract_from(&pixels, 6, 4).unwrap();
        assert!(glyph.coverage[1] > 0 && glyph.coverage[1] < 255);
        assert_eq!(glyph.colour[1], Some(to_bytes(green)));
    }

    #[test]
    fn white_and_green_parts_of_one_icon_stay_apart() {
        let green = [0.2, 0.8, 0.3];
        let mut pixels = vec![grey(0.1); 6 * 4];
        pixels[6 + 1] = grey(0.95);
        pixels[6 + 4] = green;
        let glyph = extract_from(&pixels, 6, 4).unwrap();
        // The green is dimmer than the white stroke, yet it is drawn in full, in its exact colour.
        assert_eq!(glyph.colour, vec![None, None, None, Some(to_bytes(green))]);
        assert_eq!(glyph.coverage[3], 255);
    }
}
