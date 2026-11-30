//! How sharp and how bright a photo is, in whole numbers: the same answer natively
//! and in WebAssembly, for a camera frame and for an uploaded file.
//!
//! The measure is the variance of the Laplacian of the luminance, taken on an image
//! reduced to a fixed working size so that it does not grow with the camera's
//! resolution.

use serde::Serialize;

use crate::explain::Refusal;
use crate::limits::Limit;

/// The longest edge of the image the measure is taken on.
pub const WORK_EDGE: u32 = 512;
/// The shortest long edge of a photo.
pub const MIN_LONG_EDGE: u32 = 256;
/// The longest edge of a photo.
pub const MAX_EDGE: u32 = 4096;
/// A mean luminance below this is too dark to judge sharpness by.
pub const DARK_BELOW: u8 = 40;
/// The retakes after which a photo that is still not sharp may be kept with a reason.
pub const RETAKES_BEFORE_KEEP: u8 = 2;

/// What [`measure`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Measure {
    /// The variance of the Laplacian; larger is sharper.
    pub sharpness: u32,
    /// The mean luminance, 0 to 255.
    pub brightness: u8,
}

impl Measure {
    /// Whether the photo passes the check `sharp` under `threshold`.
    pub const fn is_sharp(self, threshold: u32) -> bool {
        self.sharpness >= threshold
    }

    /// Whether the photo is too dark for its sharpness to mean much.
    pub const fn is_dark(self) -> bool {
        self.brightness < DARK_BELOW
    }
}

/// Whether a photo that is not sharp may be kept with a reason: it is at least the
/// `picture`-th different picture of its capture, counted from 1. The same file
/// sent again is no retake.
pub fn may_keep(picture: u32) -> bool {
    picture > u32::from(RETAKES_BEFORE_KEEP)
}

/// Holds a photo's size to the limits: no side above [`MAX_EDGE`], the long side at
/// least [`MIN_LONG_EDGE`].
pub fn check_size(width: u32, height: u32) -> Result<(), Refusal> {
    let (long, short) = (width.max(height), width.min(height));
    if long > MAX_EDGE {
        return Err(Refusal::limit(Limit::PhotoSide));
    }
    if long < MIN_LONG_EDGE || short == 0 {
        return Err(Refusal::photo_too_small());
    }
    Ok(())
}

/// The luminance of RGBA pixels: `(77·R + 150·G + 29·B) >> 8` each. Bytes beyond the
/// last whole pixel are not read.
pub fn luma_from_rgba(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .map(|pixel| {
            let sum =
                77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]);
            u8::try_from(sum >> 8).unwrap_or(u8::MAX)
        })
        .collect()
}

/// The image reduced by an integer box filter so that its long edge is at most
/// [`WORK_EDGE`]: each pixel is the mean of a `factor`×`factor` block.
struct Reduced {
    width: usize,
    height: usize,
    pixels: Vec<i64>,
}

fn reduce(luma: &[u8], width: usize, height: usize) -> Reduced {
    let work = WORK_EDGE as usize;
    let factor = width.max(height).div_ceil(work).max(1);
    // A side shorter than the factor still gives one row or column, from what there is.
    let (out_width, out_height) = ((width / factor).max(1), (height / factor).max(1));
    let mut pixels = Vec::with_capacity(out_width * out_height);
    for y in 0..out_height {
        let rows = y * factor..((y + 1) * factor).min(height);
        for x in 0..out_width {
            let columns = x * factor..((x + 1) * factor).min(width);
            let mut sum = 0_i64;
            for row in rows.clone() {
                let line = &luma[row * width..(row + 1) * width];
                for value in &line[columns.clone()] {
                    sum += i64::from(*value);
                }
            }
            let count = i64::try_from(rows.len() * columns.len()).unwrap_or(1);
            pixels.push(sum / count.max(1));
        }
    }
    Reduced {
        width: out_width,
        height: out_height,
        pixels,
    }
}

/// Measures the sharpness and brightness of a luminance image of `width`×`height`.
///
/// Refuses a buffer of another length than `width·height` and a size outside
/// [`check_size`]. Total otherwise: no input panics or overflows.
pub fn measure(luma: &[u8], width: u32, height: u32) -> Result<Measure, Refusal> {
    check_size(width, height)?;
    let (w, h) = (width as usize, height as usize);
    if luma.len() != w * h {
        return Err(Refusal::photo_length());
    }
    let image = reduce(luma, w, h);
    let total: i64 = image.pixels.iter().sum();
    let count = i64::try_from(image.pixels.len()).unwrap_or(1).max(1);
    let brightness = u8::try_from(total / count).unwrap_or(u8::MAX);

    // The Laplacian with the kernel [0 1 0; 1 −4 1; 0 1 0] over the interior pixels.
    let (mut n, mut s1, mut s2) = (0_i64, 0_i64, 0_i64);
    if image.width >= 3 && image.height >= 3 {
        let at = |x: usize, y: usize| image.pixels[y * image.width + x];
        for y in 1..image.height - 1 {
            for x in 1..image.width - 1 {
                let l = at(x, y - 1) + at(x, y + 1) + at(x - 1, y) + at(x + 1, y) - 4 * at(x, y);
                n += 1;
                s1 += l;
                s2 += l * l;
            }
        }
    }
    // The variance (N·S2 − S1²) / N² stays below 1020² and its terms below 2⁶³: N is
    // at most 510², a Laplacian at most 1020 in size.
    let sharpness = if n == 0 {
        0
    } else {
        u32::try_from((n * s2 - s1 * s1) / (n * n)).unwrap_or(u32::MAX)
    };
    Ok(Measure {
        sharpness,
        brightness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkerboard(width: u32, height: u32, cell: u32) -> Vec<u8> {
        (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    if (x / cell + y / cell).is_multiple_of(2) {
                        230
                    } else {
                        20
                    }
                })
            })
            .collect()
    }

    #[test]
    fn a_flat_image_measures_nothing_and_its_own_brightness() {
        for value in [0, 39, 40, 128, 255] {
            let luma = vec![value; 640 * 480];
            let found = measure(&luma, 640, 480).unwrap();
            assert_eq!(
                found,
                Measure {
                    sharpness: 0,
                    brightness: value
                }
            );
            assert_eq!(found.is_dark(), value < 40);
            assert!(!found.is_sharp(1) && found.is_sharp(0));
        }
    }

    #[test]
    fn edges_measure_high() {
        let sharp = measure(&checkerboard(1024, 768, 16), 1024, 768).unwrap();
        assert!(sharp.sharpness > 1_000, "{sharp:?}");
        assert!(sharp.is_sharp(100));
        assert!((120..=130).contains(&sharp.brightness), "{sharp:?}");
    }

    #[test]
    fn the_size_is_held_to_the_limits() {
        let refused = |w: u32, h: u32| {
            let luma = vec![0; (w as usize) * (h as usize)];
            measure(&luma, w, h).unwrap_err()
        };
        assert_eq!(refused(255, 255).code.as_str(), "invalid-input");
        assert_eq!(refused(255, 255).sentence, "Das Foto ist zu klein.");
        assert_eq!(refused(0, 300).code.as_str(), "invalid-input");
        assert_eq!(refused(4097, 300).code.as_str(), "limit-photo-side");
        assert_eq!(refused(300, 4097).code.as_str(), "limit-photo-side");
        assert_eq!(
            measure(&[0; 10], 256, 256).unwrap_err().code.as_str(),
            "invalid-input"
        );
        assert!(measure(&vec![0; 256 * 256], 256, 256).is_ok());
        assert!(measure(&vec![7; 256], 256, 1).is_ok());
        assert!(check_size(4096, 4096).is_ok());
    }

    #[test]
    fn the_largest_image_of_the_harshest_contrast_does_not_overflow() {
        let luma = checkerboard(4096, 4096, 8);
        let found = measure(&luma, 4096, 4096).unwrap();
        // Reduced by eight, every pixel is one cell: the Laplacian is ±4·210 everywhere.
        assert_eq!(found.sharpness, 840 * 840);
        let noise: Vec<u8> = (0..4096_u32 * 4096)
            .map(|i| {
                if (i.wrapping_mul(2_654_435_761) >> 13) & 1 == 0 {
                    0
                } else {
                    255
                }
            })
            .collect();
        assert!(measure(&noise, 4096, 4096).is_ok());
        let alternating: Vec<u8> = (0..512_u32 * 512)
            .map(|i| if (i % 512 + i / 512) % 2 == 0 { 0 } else { 255 })
            .collect();
        let harshest = measure(&alternating, 512, 512).unwrap();
        assert_eq!(harshest.sharpness, 1020 * 1020);
    }

    #[test]
    fn luminance_weighs_green_most() {
        assert_eq!(
            luma_from_rgba(&[
                255, 255, 255, 255, 0, 0, 0, 0, 255, 0, 0, 9, 0, 255, 0, 9, 0, 0, 255
            ]),
            [255, 0, 76, 149]
        );
        assert!(luma_from_rgba(&[1, 2, 3]).is_empty());
    }

    #[test]
    fn a_photo_may_be_kept_from_the_third_upload() {
        assert!(!may_keep(1) && !may_keep(2) && may_keep(3) && may_keep(40));
    }
}
