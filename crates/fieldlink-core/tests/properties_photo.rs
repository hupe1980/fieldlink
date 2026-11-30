//! Properties of the photo measure and of the JPEG segment walk: total on any input,
//! and what they promise about blur and metadata.

mod common;

use fieldlink_core::jpeg::{frame, strip_metadata};
use fieldlink_core::photo::{MAX_EDGE, MIN_LONG_EDGE, luma_from_rgba, measure};
use proptest::prelude::*;

fn checkerboard(width: u32, height: u32, cell: u32, dark: u8, bright: u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                if (x / cell + y / cell).is_multiple_of(2) {
                    bright
                } else {
                    dark
                }
            })
        })
        .collect()
}

/// The mean of the `(2·radius + 1)²` pixels around each pixel, edges repeated: two
/// passes of a line give the box.
fn box_blur(luma: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
    let (wide, high) = (i64::from(width), i64::from(height));
    let reach = i64::from(radius);
    let side = 2 * radius + 1;
    let index = |column: i64, row: i64| {
        let (column, row) = (column.clamp(0, wide - 1), row.clamp(0, high - 1));
        usize::try_from(row * wide + column).unwrap()
    };
    let pass = |source: &[u32], horizontal: bool| -> Vec<u32> {
        let mut out = Vec::with_capacity(source.len());
        for row in 0..high {
            for column in 0..wide {
                let sum: u32 = (-reach..=reach)
                    .map(|step| {
                        if horizontal {
                            source[index(column + step, row)]
                        } else {
                            source[index(column, row + step)]
                        }
                    })
                    .sum();
                out.push(sum / side);
            }
        }
        out
    };
    let source: Vec<u32> = luma.iter().map(|value| u32::from(*value)).collect();
    pass(&pass(&source, true), false)
        .into_iter()
        .map(|value| u8::try_from(value).unwrap())
        .collect()
}

fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, marker];
    out.extend_from_slice(&u16::try_from(payload.len() + 2).unwrap().to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Entropy-coded data as a scan holds it: a byte `FF` is followed by a stuffed zero.
fn entropy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..40).prop_map(|bytes| {
        let mut out = Vec::with_capacity(bytes.len());
        for byte in bytes {
            out.push(byte);
            if byte == 0xFF {
                out.push(0);
            }
        }
        out
    })
}

/// A file of generated header segments, two scans with generated segments between
/// them, the end marker and whatever follows it; and the entropy-coded data of
/// both scans.
fn jpeg() -> impl Strategy<Value = (Vec<u8>, Vec<u8>)> {
    let marker = || {
        prop::sample::select(vec![
            0xE0_u8, 0xE1, 0xE2, 0xE2, 0xED, 0xEF, 0xFE, 0xDB, 0xC4, 0xC0, 0xDD,
        ])
    };
    let payload = || {
        prop_oneof![
            prop::collection::vec(any::<u8>(), 0..40),
            prop::collection::vec(any::<u8>(), 0..20).prop_map(|rest| {
                let mut payload = b"ICC_PROFILE\0".to_vec();
                payload.extend(rest);
                payload
            }),
            prop::collection::vec(any::<u8>(), 9..30).prop_map(|rest| {
                let mut payload = b"JFIF\0".to_vec();
                payload.extend(rest);
                payload
            }),
        ]
    };
    (
        prop::collection::vec((marker(), payload()), 0..8),
        entropy(),
        prop::collection::vec((marker(), payload()), 0..4),
        entropy(),
        prop::collection::vec(any::<u8>(), 0..60),
    )
        .prop_map(|(segments, first, between, second, rest)| {
            let mut file = vec![0xFF, 0xD8];
            for (marker, payload) in segments {
                file.extend(segment(marker, &payload));
            }
            file.extend(segment(0xDA, &[1, 1, 0, 0, 63, 0]));
            file.extend(&first);
            for (marker, payload) in between {
                file.extend(segment(marker, &payload));
            }
            file.extend(segment(0xDA, &[1, 1, 0, 0, 63, 0]));
            file.extend(&second);
            file.extend([0xFF, 0xD9]);
            file.extend(rest);
            let data = [first, second].concat();
            (file, data)
        })
}

/// The segments of a stripped file as `(marker, payload)`, and the entropy-coded
/// data of its scans. The file ends with its end marker.
fn walk(file: &[u8]) -> (Vec<(u8, Vec<u8>)>, Vec<u8>) {
    let (mut segments, mut data, mut at) = (Vec::new(), Vec::new(), 2);
    loop {
        assert_eq!(file[at], 0xFF);
        let marker = file[at + 1];
        if marker == 0xD9 {
            assert_eq!(at + 2, file.len(), "bytes after the end marker");
            return (segments, data);
        }
        let length = usize::from(u16::from_be_bytes([file[at + 2], file[at + 3]]));
        segments.push((marker, file[at + 4..at + 2 + length].to_vec()));
        at += 2 + length;
        if marker == 0xDA {
            while !(file[at] == 0xFF && file[at + 1] != 0) {
                data.push(file[at]);
                at += 1;
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases().min(2_000)))]

    #[test]
    fn any_bytes_end_in_a_frame_or_a_refusal(
        bytes in prop::collection::vec(any::<u8>(), 0..300),
        jpeg_start in any::<bool>(),
    ) {
        let mut bytes = bytes;
        if jpeg_start {
            bytes.splice(0..0, [0xFF, 0xD8, 0xFF]);
        }
        let _ = frame(&bytes);
        if let Ok(stripped) = strip_metadata(&bytes) {
            prop_assert!(stripped.len() <= bytes.len());
            prop_assert_eq!(strip_metadata(&stripped).unwrap(), stripped);
        }
    }

    #[test]
    fn stripping_is_idempotent_and_leaves_the_scans_alone((file, data) in jpeg()) {
        let stripped = strip_metadata(&file).unwrap();
        prop_assert_eq!(&strip_metadata(&stripped).unwrap(), &stripped);
        prop_assert!(stripped.len() <= file.len());
        prop_assert_eq!(frame(&file).ok(), frame(&stripped).ok());
        let (segments, kept) = walk(&stripped);
        prop_assert_eq!(kept, data);
        // One JFIF header of its fixed size at most, a colour profile, and no other
        // application segment or comment, before the scans or between them.
        let mut headers = 0;
        for (marker, payload) in segments {
            match marker {
                0xE0 => {
                    headers += 1;
                    prop_assert!(payload.len() == 14 && payload.starts_with(b"JFIF\0"));
                    prop_assert_eq!(&payload[12..], &[0, 0]);
                }
                0xE2 => prop_assert!(payload.starts_with(b"ICC_PROFILE\0")),
                marker => prop_assert!(marker != 0xFE && !(0xE1..=0xEF).contains(&marker)),
            }
        }
        prop_assert!(headers <= 1);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn any_pixels_of_any_allowed_size_are_measured(
        width in 1_u32..700,
        height in 1_u32..700,
        seed in any::<u32>(),
        declared in prop::option::weighted(0.2, (0_u32..5_000, 0_u32..5_000)),
    ) {
        let luma: Vec<u8> = (0..width * height)
            .map(|i| (i.wrapping_mul(seed | 1).wrapping_add(seed) >> 11).to_le_bytes()[0])
            .collect();
        let (w, h) = declared.unwrap_or((width, height));
        let fits = w.max(h) >= MIN_LONG_EDGE
            && w.max(h) <= MAX_EDGE
            && w.min(h) > 0
            && u64::from(w) * u64::from(h) == u64::try_from(luma.len()).unwrap();
        let result = measure(&luma, w, h);
        prop_assert_eq!(result.is_ok(), fits);
        if let Ok(found) = result {
            prop_assert!(found.sharpness <= 1020 * 1020);
            prop_assert_eq!(measure(&luma, w, h).unwrap(), found);
        }
    }

    #[test]
    fn a_flat_image_measures_zero(width in 256_u32..1200, height in 1_u32..900, value in any::<u8>()) {
        let luma = vec![value; usize::try_from(width * height).unwrap()];
        let found = measure(&luma, width, height).unwrap();
        prop_assert_eq!((found.sharpness, found.brightness), (0, value));
    }

    #[test]
    fn a_blurred_checkerboard_never_measures_more_than_its_source(
        width in 256_u32..900,
        height in 256_u32..700,
        cell in 4_u32..48,
        radius in 1_u32..6,
        dark in 0_u8..100,
        contrast in 60_u8..150,
    ) {
        let source = checkerboard(width, height, cell, dark, dark + contrast);
        let blurred = box_blur(&source, width, height, radius);
        let sharp = measure(&source, width, height).unwrap();
        let soft = measure(&blurred, width, height).unwrap();
        prop_assert!(soft.sharpness <= sharp.sharpness, "{:?} > {:?}", soft, sharp);
    }

    #[test]
    fn luminance_has_one_value_per_pixel(rgba in prop::collection::vec(any::<u8>(), 0..64)) {
        let luma = luma_from_rgba(&rgba);
        prop_assert_eq!(luma.len(), rgba.len() / 4);
        for (pixel, value) in rgba.chunks_exact(4).zip(&luma) {
            let (low, high) = (pixel[..3].iter().min().unwrap(), pixel[..3].iter().max().unwrap());
            prop_assert!(*value <= *high && *value >= low.saturating_sub(1));
        }
    }
}
