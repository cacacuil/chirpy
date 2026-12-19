//! Pictures the core hands to an interface, and the conversions that make
//! them: decoded video and camera frames, picture previews.
//!
//! An [`Rgba`] is plain bytes, so the core needs no interface toolkit to
//! produce one; each interface turns it into its own texture at its edge.

use std::sync::Arc;

/// An RGBA8 picture with premultiplied alpha, rows top to bottom.
///
/// Cloning shares the pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct Rgba {
    /// Pixels a row.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// `width * height` pixels of four bytes: red, green, blue, alpha.
    pub pixels: Arc<[u8]>,
}

impl Rgba {
    /// A picture of `width` by `height` from premultiplied RGBA bytes.
    ///
    /// # Panics
    ///
    /// When `pixels` is not four bytes for every pixel.
    pub fn new(width: usize, height: usize, pixels: impl Into<Arc<[u8]>>) -> Self {
        let pixels = pixels.into();
        assert_eq!(pixels.len(), width * height * 4, "four bytes a pixel");
        Self {
            width,
            height,
            pixels,
        }
    }

    /// A picture of one colour, given premultiplied.
    pub fn filled(width: usize, height: usize, color: [u8; 4]) -> Self {
        Self::new(width, height, color.repeat(width * height))
    }

    /// A picture from straight (not premultiplied) RGBA bytes.
    pub fn from_unmultiplied(width: usize, height: usize, rgba: &[u8]) -> Self {
        let pixels: Vec<u8> = rgba
            .chunks_exact(4)
            .flat_map(|pixel| premultiply([pixel[0], pixel[1], pixel[2], pixel[3]]))
            .collect();
        Self::new(width, height, pixels)
    }

    /// Width and height.
    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    /// The pixel at column `x` of row `y`.
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let at = (y * self.width + x) * 4;
        [
            self.pixels[at],
            self.pixels[at + 1],
            self.pixels[at + 2],
            self.pixels[at + 3],
        ]
    }

    /// Every pixel in order, for tests and small pictures.
    pub fn colors(&self) -> Vec<[u8; 4]> {
        self.pixels
            .chunks_exact(4)
            .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
            .collect()
    }
}

impl std::fmt::Debug for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rgba")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// One straight RGBA pixel with its colour multiplied by its alpha, rounded
/// to the nearest value exactly as egui's `Color32::from_rgba_unmultiplied`.
pub fn premultiply([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    match a {
        0 => [0; 4],
        255 => [r, g, b, a],
        a => {
            let scale = |channel: u8| {
                let p = u16::from(channel) * u16::from(a) + 128;
                ((p + (p >> 8)) >> 8) as u8
            };
            [scale(r), scale(g), scale(b), a]
        }
    }
}

/// Converts a YUV 4:2:0 picture to RGB, scaled to `out` when it differs from `size`.
///
/// Shared with the call screen, which has raw camera planes and decoded peer frames rather than a
/// whole file to play. `turns` is quarter turns clockwise to apply while converting; a call passes
/// [`orientation_turns`] of the peer's `device_orientation`, and `out` stays the size the picture
/// has *before* those turns, since the rotation swaps the result's sides.
pub fn rgb_image(
    y: &[u8],
    u: &[u8],
    v: &[u8],
    strides: (usize, usize, usize),
    size: (usize, usize),
    out: (usize, usize),
    turns: u8,
) -> Rgba {
    convert(
        &Planes {
            y,
            u,
            v,
            strides,
            size,
        },
        out,
        turns,
    )
}

/// How many quarter turns clockwise a peer's `device_orientation` asks the picture to take.
///
/// WhatsApp's low two bits are a counter-clockwise quarter-turn count, not a clockwise one: the
/// shipped web renderer applies `rotate(Math.PI * (orientation - 1) / 2)`, and whatsapp-rust's own
/// `voip-cli` example undoes the same value with `transpose=cclock` for 1 and `transpose=clock`
/// for 3 (`examples/voip-cli/src/video.rs`). [`convert`] turns clockwise, so the count flips; 2 is
/// its own inverse. Anything else, including the 0 an upright camera reports, is no turn at all.
pub fn orientation_turns(orientation: u8) -> u8 {
    match orientation & 0x03 {
        1 => 3,
        2 => 2,
        3 => 1,
        _ => 0,
    }
}

/// A YUV 4:2:0 picture as the decoder leaves it.
pub struct Planes<'a> {
    /// Luma, `strides.0` bytes a row.
    pub y: &'a [u8],
    /// Blue-difference chroma at half size, `strides.1` bytes a row.
    pub u: &'a [u8],
    /// Red-difference chroma at half size, `strides.2` bytes a row.
    pub v: &'a [u8],
    /// Bytes per row of each plane.
    pub strides: (usize, usize, usize),
    /// Width and height of the luma plane.
    pub size: (usize, usize),
}

/// Converts limited-range BT.601 YUV to RGB at `out` size, turned clockwise
/// by `turns` quarter turns. Scaling happens during the conversion, one
/// sample per output pixel, so a large video costs about as much as a small
/// one; when scaling, luma is averaged over the first two by two source
/// pixels each output pixel covers, which keeps downscaled edges smooth.
pub fn convert(planes: &Planes<'_>, out: (usize, usize), turns: u8) -> Rgba {
    let (width, height) = planes.size;
    let (out_width, out_height) = out;
    let turned = if turns % 2 == 1 {
        [out_height, out_width]
    } else {
        [out_width, out_height]
    };
    let scaling = out != planes.size;
    let mut pixels = vec![0u8; out_width * out_height * 4];
    for oy in 0..out_height {
        let sy = (oy * height / out_height).min(height - 1);
        let below = if scaling {
            (sy + 1).min(height - 1)
        } else {
            sy
        };
        let luma = &planes.y[sy * planes.strides.0..];
        let luma_below = &planes.y[below * planes.strides.0..];
        let u = &planes.u[sy / 2 * planes.strides.1..];
        let v = &planes.v[sy / 2 * planes.strides.2..];
        for ox in 0..out_width {
            let sx = (ox * width / out_width).min(width - 1);
            let right = if scaling { (sx + 1).min(width - 1) } else { sx };
            let y = (u32::from(luma[sx])
                + u32::from(luma[right])
                + u32::from(luma_below[sx])
                + u32::from(luma_below[right])
                + 2)
                / 4;
            let (tx, ty) = match turns {
                1 => (out_height - 1 - oy, ox),
                2 => (out_width - 1 - ox, out_height - 1 - oy),
                3 => (oy, out_width - 1 - ox),
                _ => (ox, oy),
            };
            let at = (ty * turned[0] + tx) * 4;
            pixels[at..at + 4].copy_from_slice(&rgb(
                y as i32,
                i32::from(u[sx / 2]),
                i32::from(v[sx / 2]),
            ));
        }
    }
    Rgba::new(turned[0], turned[1], pixels)
}

/// One limited-range BT.601 pixel in RGB.
fn rgb(y: i32, u: i32, v: i32) -> [u8; 4] {
    let (c, d, e) = (298 * (y - 16), u - 128, v - 128);
    let channel = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
    [
        channel(c + 409 * e),
        channel(c - 100 * d - 208 * e),
        channel(c + 516 * d),
        255,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_scales_and_turns_the_picture() {
        // Four by two: a dark left half and a white right half, neutral colour.
        let y = [16, 16, 235, 235, 16, 16, 235, 235];
        let chroma = [128, 128];
        let planes = Planes {
            y: &y,
            u: &chroma,
            v: &chroma,
            strides: (4, 2, 2),
            size: (4, 2),
        };
        let black = [0, 0, 0, 255];
        let white = [255, 255, 255, 255];
        let full = convert(&planes, (4, 2), 0);
        assert_eq!(full.size(), [4, 2]);
        assert_eq!(full.colors()[..4], [black, black, white, white]);
        let half = convert(&planes, (2, 1), 0);
        assert_eq!(half.colors(), [black, white]);
        // A quarter turn clockwise puts the left half on top.
        let turned = convert(&planes, (2, 1), 1);
        assert_eq!(turned.size(), [1, 2]);
        assert_eq!(turned.colors(), [black, white]);
        let upside_down = convert(&planes, (2, 1), 2);
        assert_eq!(upside_down.colors(), [white, black]);
        let back = convert(&planes, (2, 1), 3);
        assert_eq!(back.colors(), [white, black]);
    }

    #[test]
    fn a_peer_orientation_turns_the_picture_upright() {
        // The low two bits are the rotation; the keyframe flag rides in a higher bit.
        assert_eq!(orientation_turns(0), 0);
        assert_eq!(orientation_turns(1), 3);
        assert_eq!(orientation_turns(2), 2);
        assert_eq!(orientation_turns(3), 1);
        assert_eq!(orientation_turns(0x08 | 1), 3);

        // A four by two picture, dark on the left. A peer whose device orientation is one quarter
        // turn counter-clockwise has sent it rotated, so it must be turned back the same amount:
        // the picture comes out portrait, two wide by four tall, with the half that was on the
        // right now on top.
        let y = [16, 16, 235, 235, 16, 16, 235, 235];
        let chroma = [128, 128];
        let planes = Planes {
            y: &y,
            u: &chroma,
            v: &chroma,
            strides: (4, 2, 2),
            size: (4, 2),
        };
        let black = [0, 0, 0, 255];
        let white = [255, 255, 255, 255];
        let upright = convert(&planes, (4, 2), orientation_turns(1));
        assert_eq!(
            upright.size(),
            [2, 4],
            "the sides swap, so a portrait stays portrait"
        );
        assert_eq!(
            upright.colors(),
            [white, white, white, white, black, black, black, black]
        );
        // An upright frame is left alone, and a half turn swaps the halves without reshaping.
        let alone = convert(&planes, (4, 2), orientation_turns(0));
        assert_eq!(alone.size(), [4, 2]);
        assert_eq!(alone.colors()[..4], [black, black, white, white]);
        let halves = convert(&planes, (4, 2), orientation_turns(2));
        assert_eq!(halves.size(), [4, 2]);
        assert_eq!(halves.colors()[..4], [white, white, black, black]);
    }

    #[test]
    fn primaries_convert_to_their_colours() {
        let near = |a: [u8; 4], b: [u8; 3]| {
            a[0].abs_diff(b[0]) <= 2 && a[1].abs_diff(b[1]) <= 2 && a[2].abs_diff(b[2]) <= 2
        };
        // Limited-range BT.601 red, green, and blue.
        assert!(near(rgb(81, 90, 240), [255, 0, 0]));
        assert!(near(rgb(145, 54, 34), [0, 255, 0]));
        assert!(near(rgb(41, 240, 110), [0, 0, 255]));
    }
}
