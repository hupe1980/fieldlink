//! The sample photos of development mode: drawn plates, no real meter and no real
//! place, written as JPEG so that the road can be walked without a camera.

use std::path::Path;

/// The size of every sample photo.
pub const WIDTH: u16 = 1600;
/// The size of every sample photo.
pub const HEIGHT: u16 = 1200;

/// The file names, in the order they are listed.
pub const NAMES: [&str; 6] = [
    "alt-zaehler.jpg",
    "neu-zaehler.jpg",
    "neu-zaehler-unscharf.jpg",
    "neu-zaehler-dunkel.jpg",
    "tuer.jpg",
    "schrank.jpg",
];

/// A grey picture; colour would add nothing the measure reads.
struct Canvas {
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(value: u8) -> Self {
        Self {
            pixels: vec![value; usize::from(WIDTH) * usize::from(HEIGHT)],
        }
    }

    fn rect(&mut self, x: usize, y: usize, width: usize, height: usize, value: u8) {
        let (w, h) = (usize::from(WIDTH), usize::from(HEIGHT));
        for row in y.min(h)..(y + height).min(h) {
            let line = &mut self.pixels[row * w..(row + 1) * w];
            line[x.min(w)..(x + width).min(w)].fill(value);
        }
    }

    /// One digit as seven bars, `size` wide and twice as high.
    fn digit(&mut self, digit: u8, x: usize, y: usize, size: usize, value: u8) {
        const BARS: [u8; 10] = [
            0b111_0111, 0b001_0010, 0b101_1101, 0b101_1011, 0b011_1010, 0b110_1011, 0b110_1111,
            0b101_0010, 0b111_1111, 0b111_1011,
        ];
        let thick = size / 5;
        let bars = BARS[usize::from(digit % 10)];
        let places = [
            (0, 0, size, thick),
            (0, 0, thick, size),
            (size - thick, 0, thick, size),
            (0, size - thick / 2, size, thick),
            (0, size, thick, size),
            (size - thick, size, thick, size),
            (0, 2 * size - thick, size, thick),
        ];
        for (index, (dx, dy, width, height)) in places.into_iter().enumerate() {
            if bars & (0b100_0000 >> index) != 0 {
                self.rect(x + dx, y + dy, width, height, value);
            }
        }
    }

    fn digits(&mut self, text: &[u8], x: usize, y: usize, size: usize, value: u8) {
        for (index, digit) in text.iter().enumerate() {
            self.digit(*digit, x + index * (size + size / 2), y, size, value);
        }
    }

    /// A square of modules, dark or light by a fixed sequence, like a printed code.
    fn code(&mut self, x: usize, y: usize, modules: usize, module: usize, seed: u32, dark: u8) {
        let mut state = seed;
        for row in 0..modules {
            for column in 0..modules {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let edge = row == 0 || column == 0;
                if edge || state >> 30 & 1 == 1 {
                    self.rect(x + column * module, y + row * module, module, module, dark);
                }
            }
        }
    }

    /// Fine parallel lines, the first thing a blur takes away.
    fn lines(&mut self, x: usize, y: usize, width: usize, count: usize, value: u8) {
        for index in 0..count {
            self.rect(x, y + index * 16, width, 6, value);
        }
    }

    /// The mean of the box of `2·radius + 1` pixels around each pixel, twice: a
    /// picture taken with a moving hand.
    fn blur(&mut self, radius: usize) {
        let (w, h) = (usize::from(WIDTH), usize::from(HEIGHT));
        let side = u32::try_from(2 * radius + 1).unwrap_or(1);
        for _ in 0..2 {
            for horizontal in [true, false] {
                let source = self.pixels.clone();
                let (lines, length) = if horizontal { (h, w) } else { (w, h) };
                for line in 0..lines {
                    let at = |i: usize| {
                        if horizontal {
                            line * w + i
                        } else {
                            i * w + line
                        }
                    };
                    for i in 0..length {
                        let sum: u32 = (i.saturating_sub(radius)..=(i + radius).min(length - 1))
                            .map(|j| u32::from(source[at(j)]))
                            .sum();
                        let missing = side
                            - u32::try_from(
                                (i + radius).min(length - 1) - i.saturating_sub(radius) + 1,
                            )
                            .unwrap_or(side);
                        // Beyond the border the picture goes on as its edge pixel.
                        let edge = u32::from(source[at(if i < radius { 0 } else { length - 1 })]);
                        let value = (sum + missing * edge) / side;
                        self.pixels[at(i)] = u8::try_from(value).unwrap_or(u8::MAX);
                    }
                }
            }
        }
    }

    /// The picture as a cellar without light shows it.
    fn darken(&mut self) {
        for pixel in &mut self.pixels {
            *pixel = 2 + *pixel / 4;
        }
    }

    fn jpeg(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut out, 90);
        encoder
            .encode(&self.pixels, WIDTH, HEIGHT, jpeg_encoder::ColorType::Luma)
            .map_err(|error| error.to_string())?;
        Ok(out)
    }
}

/// A meter's face: a plate with its number, a counter, a code and a ruled field.
fn meter(serial: &[u8], counter: &[u8], seed: u32) -> Canvas {
    let mut canvas = Canvas::new(92);
    canvas.rect(180, 120, 1240, 960, 214);
    canvas.rect(180, 120, 1240, 14, 40);
    canvas.rect(180, 1066, 1240, 14, 40);
    canvas.rect(180, 120, 14, 960, 40);
    canvas.rect(1406, 120, 14, 960, 40);
    canvas.digits(serial, 250, 200, 36, 30);
    canvas.rect(250, 420, 720, 220, 24);
    canvas.digits(counter, 290, 458, 72, 236);
    canvas.code(1040, 400, 26, 12, seed, 28);
    canvas.lines(250, 720, 700, 18, 60);
    canvas.lines(1040, 760, 312, 16, 60);
    canvas
}

/// A locked door: panels, a handle and a lock, with the grain of its wood.
fn door() -> Canvas {
    let mut canvas = Canvas::new(150);
    canvas.rect(380, 60, 840, 1140, 96);
    for (x, y) in [(450, 130), (830, 130), (450, 660), (830, 660)] {
        canvas.rect(x, y, 320, 460, 70);
        canvas.rect(x + 24, y + 24, 272, 412, 112);
        canvas.lines(x + 40, y + 48, 240, 23, 84);
    }
    canvas.rect(1130, 560, 60, 150, 30);
    canvas.rect(1146, 730, 28, 44, 20);
    canvas.code(60, 420, 20, 12, 77, 60);
    canvas
}

/// A meter cabinet: fields with covers, breakers and their labels.
fn cabinet() -> Canvas {
    let mut canvas = Canvas::new(120);
    canvas.rect(100, 80, 1400, 1040, 200);
    for row in 0..3 {
        for column in 0..4 {
            let (x, y) = (150 + column * 340, 130 + row * 330);
            canvas.rect(x, y, 300, 290, 60);
            canvas.rect(x + 14, y + 14, 272, 262, 176);
            canvas.lines(x + 30, y + 40, 150, 6, 50);
            canvas.code(
                x + 150,
                y + 150,
                9,
                12,
                3 + u32::try_from(row * 4 + column).unwrap_or(0),
                40,
            );
            canvas.digits(
                &[
                    u8::try_from(row + 1).unwrap_or(0),
                    u8::try_from(column).unwrap_or(0),
                ],
                x + 30,
                y + 170,
                30,
                30,
            );
        }
    }
    canvas
}

/// Every sample photo as `(name, JPEG bytes)`.
pub fn all() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let old = meter(&[1, 1, 6, 0, 1, 3, 1, 3, 7, 5], &[0, 4, 5, 2, 1, 0], 11);
    let new = || meter(&[1, 1, 6, 0, 7, 7, 7, 0, 0, 1], &[0, 0, 0, 0, 0, 0], 23);
    let mut blurred = new();
    blurred.blur(14);
    let mut dark = new();
    dark.darken();
    let pictures = [old, new(), blurred, dark, door(), cabinet()];
    NAMES
        .into_iter()
        .zip(pictures)
        .map(|(name, canvas)| Ok((name, canvas.jpeg()?)))
        .collect()
}

/// Writes the sample photos into `dir`.
pub fn write(dir: &Path) -> Result<String, Vec<String>> {
    let fault = |error: String| vec![error];
    std::fs::create_dir_all(dir).map_err(|error| fault(format!("{}: {error}", dir.display())))?;
    let photos = all().map_err(fault)?;
    for (name, bytes) in &photos {
        let path = dir.join(name);
        std::fs::write(&path, bytes)
            .map_err(|error| fault(format!("{}: {error}", path.display())))?;
    }
    Ok(format!(
        "📷 sample photos: {} pictures in {}",
        photos.len(),
        dir.display()
    ))
}

#[cfg(test)]
mod tests {
    use fieldlink_core::photo::{DARK_BELOW, Measure, measure};
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    use super::*;

    fn measured(bytes: &[u8]) -> Measure {
        let frame = fieldlink_core::jpeg::frame(bytes).unwrap();
        assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        let luma = decoder.decode().unwrap();
        measure(&luma, u32::from(WIDTH), u32::from(HEIGHT)).unwrap()
    }

    #[test]
    fn the_committed_photos_are_the_drawn_ones_and_hold_the_gap() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/musterstadt/fotos");
        let mut found: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        found.sort();
        let mut names = NAMES.map(str::to_owned).to_vec();
        names.sort();
        assert_eq!(found, names);
        for (name, drawn) in all().unwrap() {
            let committed = std::fs::read(dir.join(name)).unwrap();
            assert!(
                committed == drawn,
                "{name} differs from what `cargo xtask sample-photos` writes"
            );
            // A sample carries no metadata, as no photo the service stores does.
            assert_eq!(
                fieldlink_core::jpeg::strip_metadata(&committed).unwrap(),
                committed
            );
            assert!(committed.len() < 600 * 1024, "{name}: {}", committed.len());
            let found = measured(&committed);
            if name.contains("unscharf") {
                assert!(found.sharpness <= 50, "{name}: {found:?}");
            } else {
                assert!(found.sharpness >= 200, "{name}: {found:?}");
            }
            assert_eq!(
                found.is_dark(),
                name.contains("dunkel"),
                "{name}: {found:?}"
            );
            if name.contains("dunkel") {
                assert!(found.brightness < DARK_BELOW);
            }
        }
    }
}
