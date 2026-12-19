//! Chirpy's mark as pixels: window and tray icons, with the unread badge.

/// Embedded SVG app logo used across platform surfaces.
const MARK: &[u8] = include_bytes!("../../../packaging/icons/chirpy.svg");
/// The same mark without its rim and shading, which blur below this size.
const SMALL_MARK: &[u8] = include_bytes!("../../../packaging/icons/chirpy-small.svg");
const SMALL_BELOW: usize = 40;

/// Rasterizes the logo to straight-alpha RGBA.
pub fn app_icon_rgba(size: usize) -> Vec<u8> {
    let mark = if size < SMALL_BELOW { SMALL_MARK } else { MARK };
    match render_mark(mark, size) {
        Some(rgba) => rgba,
        // Fall back to an accent disc if the embedded SVG cannot render.
        None => plain_disc(size),
    }
}

fn render_mark(mark: &[u8], size: usize) -> Option<Vec<u8>> {
    let side = size.max(1) as u32;
    let tree = resvg::usvg::Tree::from_data(mark, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
    let scale = side as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(
        pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect(),
    )
}

fn plain_disc(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let center = size as f32 / 2.0;
    let radius = center - 2.0;
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = ((px - center).powi(2) + (py - center).powi(2)).sqrt();
            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
            let index = (y * size + x) * 4;
            rgba[index] = 250;
            rgba[index + 1] = 250;
            rgba[index + 2] = 250;
            rgba[index + 3] = (coverage * 255.0) as u8;
        }
    }
    rgba
}

/// Converts the logo to a monochrome macOS menu-bar template: the disc,
/// with the bird cut out of it.
pub fn tray_template_rgba(size: usize) -> Vec<u8> {
    // The flat mark at every size: a template has no room for shading.
    let mut rgba = render_mark(SMALL_MARK, size).unwrap_or_else(|| plain_disc(size));
    // The disc's light against the ink's says how much of a pixel is disc.
    const INK: f32 = 9.0;
    const DISC: f32 = 250.0;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let disc = ((f32::from(pixel[1]) - INK) / (DISC - INK)).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * disc).round() as u8;
        pixel[0] = 0;
        pixel[1] = 0;
        pixel[2] = 0;
    }
    rgba
}

/// Whether the Windows taskbar is dark, when Windows says.
#[cfg(windows)]
pub fn windows_taskbar_dark() -> Option<bool> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide("SystemUsesLightTheme");
    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both names end in NUL and `light` holds the `size` bytes asked for.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut light).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(light == 0)
}

/// The largest count the tray icon spells out; more reads "9+".
const TRAY_BADGE_MAX: u32 = 9;

/// A tray icon: the app's, or its monochrome shape.
type TrayIcon = fn(usize) -> Vec<u8>;

/// The tray icon and its monochrome template for `count` unread chats. The
/// tray takes plain functions, so each badge is one of its own.
pub fn tray_icons(count: u32) -> (TrayIcon, TrayIcon) {
    fn pair<const COUNT: u32>() -> (TrayIcon, TrayIcon) {
        (
            |size| badged(app_icon_rgba(size), size, COUNT, false),
            |size| badged(tray_template_rgba(size), size, COUNT, true),
        )
    }
    match tray_badge_level(count) {
        0 => (app_icon_rgba, tray_template_rgba),
        1 => pair::<1>(),
        2 => pair::<2>(),
        3 => pair::<3>(),
        4 => pair::<4>(),
        5 => pair::<5>(),
        6 => pair::<6>(),
        7 => pair::<7>(),
        8 => pair::<8>(),
        9 => pair::<9>(),
        _ => pair::<{ TRAY_BADGE_MAX + 1 }>(),
    }
}

/// What the tray's badge shows for `count`: counts above
/// `TRAY_BADGE_MAX` draw alike, so they need no new icon.
pub fn tray_badge_level(count: u32) -> u32 {
    count.min(TRAY_BADGE_MAX + 1)
}

/// Five rows of three columns per digit from 1 to 9, top bit first, small
/// enough to read in a tray icon.
const BADGE_DIGITS: [[u8; 5]; 9] = [
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b011, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
const BADGE_PLUS: [u8; 5] = [0b000, 0b010, 0b111, 0b010, 0b000];

/// Draws the unread badge on the top right of an icon: a disc with a clear
/// ring around it and the count inside. In a `template`, which is one colour
/// the panel may repaint, the digits are holes in the disc; otherwise they
/// are white on red. `level` comes from [`tray_badge_level`].
fn badged(mut rgba: Vec<u8>, size: usize, level: u32, template: bool) -> Vec<u8> {
    const RED: [u8; 3] = [0xe5, 0x39, 0x35];
    let radius = size as f32 * 0.3;
    let center = (size as f32 - radius, radius);
    let ring = size as f32 / 20.0;
    // The glyphs, in columns, with a column between two.
    let more = level > TRAY_BADGE_MAX;
    let digit = BADGE_DIGITS[(level.clamp(1, TRAY_BADGE_MAX) - 1) as usize];
    let columns = if more { 7 } else { 3 };
    let cell = (size / 16).max(1);
    let left = (center.0 - (columns * cell) as f32 / 2.0).round() as isize;
    let top = (center.1 - (5 * cell) as f32 / 2.0).round() as isize;
    let inked = |x: usize, y: usize| {
        let (x, y) = (x as isize - left, y as isize - top);
        if x < 0 || y < 0 {
            return false;
        }
        let (column, row) = (x as usize / cell, y as usize / cell);
        if row >= 5 || column >= columns {
            return false;
        }
        match column {
            0..=2 => digit[row] >> (2 - column) & 1 == 1,
            3 => false,
            _ => BADGE_PLUS[row] >> (6 - column) & 1 == 1,
        }
    };
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % size, index / size);
        let distance =
            ((x as f32 + 0.5 - center.0).powi(2) + (y as f32 + 0.5 - center.1).powi(2)).sqrt();
        if distance >= radius + ring + 0.5 {
            continue;
        }
        let disc = (radius - distance + 0.5).clamp(0.0, 1.0);
        let colour = if template { [0, 0, 0] } else { RED };
        pixel[..3].copy_from_slice(&colour);
        pixel[3] = (disc * 255.0) as u8;
        if inked(x, y) {
            if template {
                pixel[3] = 0;
            } else {
                pixel[..4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_icon_draws_without_svg_filters() {
        // Qt's SVG renderer rejects filter primitives such as feFuncA, and a
        // tray that asks for the themed icon then draws a missing-icon
        // marker (#396).
        let svg = std::str::from_utf8(MARK).expect("the icon is UTF-8");
        assert!(!svg.contains("<filter"), "packaging/icons/chirpy.svg");
    }
    #[test]
    fn icon_is_opaque_in_the_middle_and_clear_at_the_corners() {
        let icon = app_icon_rgba(32);
        assert_eq!(icon[3], 0);
        let middle = (16 * 32 + 16) * 4;
        assert_eq!(icon[middle + 3], 255);
    }
    /// The menu-bar template is the disc with the bubble cut out: solid in
    /// the bubble's middle, clear along its outline and outside the disc.
    #[test]
    fn the_tray_icon_counts_unread_chats_up_to_nine_and_more() {
        use super::{app_icon_rgba, tray_icons, tray_template_rgba};
        let size = 32;
        assert_eq!(tray_icons(0).0(size), app_icon_rgba(size));
        assert_eq!(tray_icons(0).1(size), tray_template_rgba(size));
        assert_eq!(tray_icons(10).0(size), tray_icons(250).0(size));
        let icons: Vec<_> = (1..=10).map(|count| tray_icons(count).0(size)).collect();
        for (index, icon) in icons.iter().enumerate() {
            assert_ne!(*icon, app_icon_rgba(size));
            for other in &icons[index + 1..] {
                assert_ne!(icon, other, "each count draws differently");
            }
        }
        // The digits are white on the colour icon and holes in the template,
        // so they survive being painted one colour.
        let white = |rgba: &[u8]| rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]);
        assert!(white(&tray_icons(5).0(size)));
        let template = tray_icons(5).1(size);
        let pixel = |x: usize, y: usize| template[(y * size + x) * 4 + 3];
        let (radius, centre) = (size as f32 * 0.3, size as f32 * 0.7);
        let (x, y) = (centre as usize, radius as usize);
        assert_ne!(tray_template_rgba(size), template);
        assert!((0..size).any(|column| pixel(column, y) == 255));
        assert!(
            (x - 4..x + 4).any(|column| pixel(column, y) == 0),
            "a hole inside the disc"
        );
        for size in [16, 22, 36, 64] {
            assert_eq!(tray_icons(12).0(size).len(), size * size * 4);
            assert_eq!(tray_icons(12).1(size).len(), size * size * 4);
        }
    }
    #[test]
    fn the_tray_template_cuts_the_bird_out_of_the_disc() {
        let size = 64;
        let template = tray_template_rgba(size);
        let alpha = |x: usize, y: usize| template[(y * size + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(32, 4), 255, "the rim is disc");
        assert!(alpha(30, 36) < 40, "the bird's body is cut out");
        assert_eq!(alpha(32, 60), 255, "so is the disc below it");
        assert!(
            template
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3] == [0, 0, 0])
        );
    }
    /// Both marks render, the large one with its filters.
    #[test]
    fn both_marks_render() {
        assert!(render_mark(MARK, 128).is_some());
        assert!(render_mark(SMALL_MARK, 22).is_some());
    }
}
