//! A JPEG file's segments, walked without decoding: the frame's size, and the file
//! without the segments that carry metadata.

use crate::explain::Refusal;

/// A frame header is looked for within this many bytes; a file that hides its frame
/// behind more than that is not a photo.
pub const FRAME_SEARCH_BYTES: usize = 1024 * 1024;

/// The size a JPEG's frame header declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The width in pixels.
    pub width: u16,
    /// The height in pixels.
    pub height: u16,
}

const SOI: u8 = 0xD8;
const EOI: u8 = 0xD9;
const SOS: u8 = 0xDA;
const SOF2: u8 = 0xC2;
const APP0: u8 = 0xE0;
const APP2: u8 = 0xE2;
const APP15: u8 = 0xEF;
const COM: u8 = 0xFE;
const ICC: &[u8] = b"ICC_PROFILE\0";
const JFIF: &[u8] = b"JFIF\0";
/// The bytes of a JFIF header before its thumbnail's size: identifier, version,
/// units and density.
const JFIF_FIXED: usize = 12;

/// One marker segment before the first scan.
struct Segment {
    marker: u8,
    /// Where the segment begins, fill bytes included.
    start: usize,
    /// Where its payload begins, after the length.
    payload: usize,
    /// Where the next segment begins.
    end: usize,
}

/// Reads the segment at `at`. `None` for anything that is not a whole segment.
fn segment(bytes: &[u8], at: usize) -> Option<Segment> {
    if *bytes.get(at)? != 0xFF {
        return None;
    }
    let mut marker_at = at.checked_add(1)?;
    // Any number of fill bytes may stand before a marker.
    while *bytes.get(marker_at)? == 0xFF {
        marker_at = marker_at.checked_add(1)?;
    }
    let marker = bytes[marker_at];
    let after = marker_at.checked_add(1)?;
    match marker {
        0x00 => None,
        // Markers that stand alone, without a length.
        0x01 | 0xD0..=0xD7 | SOI | EOI => Some(Segment {
            marker,
            start: at,
            payload: after,
            end: after,
        }),
        _ => {
            let length = usize::from(u16::from_be_bytes([
                *bytes.get(after)?,
                *bytes.get(after.checked_add(1)?)?,
            ]));
            let end = after.checked_add(length)?;
            (length >= 2 && end <= bytes.len()).then_some(Segment {
                marker,
                start: at,
                payload: after.checked_add(2)?,
                end,
            })
        }
    }
}

fn starts_as_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, SOI, 0xFF])
}

/// The size the first baseline or extended frame header declares.
///
/// Refuses what does not begin as a JPEG, a truncated segment, another kind of
/// frame, and a file without a frame before its first scan or within
/// [`FRAME_SEARCH_BYTES`]. A progressive frame is refused by name: decoding one
/// holds every coefficient of the picture in memory at once.
pub fn frame(bytes: &[u8]) -> Result<Frame, Refusal> {
    if !starts_as_jpeg(bytes) {
        return Err(Refusal::not_a_jpeg());
    }
    let mut at = 2;
    while at < FRAME_SEARCH_BYTES {
        let segment = segment(bytes, at).ok_or_else(Refusal::not_a_jpeg)?;
        match segment.marker {
            0xC0 | 0xC1 => {
                let size = bytes
                    .get(segment.payload..segment.end)
                    .and_then(|payload| payload.get(1..5));
                let Some(&[h1, h0, w1, w0]) = size else {
                    return Err(Refusal::not_a_jpeg());
                };
                return Ok(Frame {
                    width: u16::from_be_bytes([w1, w0]),
                    height: u16::from_be_bytes([h1, h0]),
                });
            }
            SOF2 => return Err(Refusal::progressive_jpeg()),
            // A lossless, differential or arithmetic frame, a scan or the end: no
            // frame this service decodes comes first.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | SOS | EOI => break,
            _ => at = segment.end,
        }
    }
    Err(Refusal::not_a_jpeg())
}

/// Copies a segment unless it carries metadata. Every application segment and every
/// comment goes, but the first JFIF header, cut to its fixed 16 bytes so that no
/// thumbnail rides in it, and a colour profile.
fn keep(bytes: &[u8], segment: &Segment, jfif: &mut bool, out: &mut Vec<u8>) {
    let payload = bytes.get(segment.payload..segment.end).unwrap_or_default();
    match segment.marker {
        APP0 => {
            if let Some(header) = payload.get(..JFIF_FIXED).filter(|_| !*jfif)
                && header.starts_with(JFIF)
            {
                *jfif = true;
                out.extend_from_slice(&[0xFF, APP0, 0, 16]);
                out.extend_from_slice(header);
                // The size of the thumbnail: none.
                out.extend_from_slice(&[0, 0]);
            }
        }
        APP2 if payload.starts_with(ICC) => {
            out.extend_from_slice(&bytes[segment.start..segment.end]);
        }
        // JPG0–JPG13 and JPG are reserved: no decoder reads a picture from them, so
        // they could only carry what the file should not.
        marker
            if (APP0..=APP15).contains(&marker)
                || marker == COM
                || (0xF0..=0xFD).contains(&marker)
                || marker == 0xC8 => {}
        _ => out.extend_from_slice(&bytes[segment.start..segment.end]),
    }
}

/// Where the entropy-coded data that begins at `from` ends: at the next marker that
/// is neither a stuffed byte nor a restart. `None` if the data runs to the end of
/// the file.
fn scan_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        at += bytes.get(at..)?.iter().position(|byte| *byte == 0xFF)?;
        match *bytes.get(at + 1)? {
            0x00 | 0xD0..=0xD7 => at += 2,
            // A fill byte: the marker, if it is one, begins at the next.
            0xFF => at += 1,
            _ => return Some(at),
        }
    }
}

/// The file without its metadata: every application segment, every comment and every
/// reserved segment (JPG0–JPG13, JPG) is removed, before the first scan and between
/// scans, except the JFIF header (kept
/// without a thumbnail) and a colour profile in APP2; the file ends with its end
/// marker, whatever followed it.
///
/// Refuses what does not begin as a JPEG, a truncated segment, a file without a
/// scan and one without an end marker. Stripping twice gives what stripping once
/// gives.
pub fn strip_metadata(bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    if !starts_as_jpeg(bytes) {
        return Err(Refusal::not_a_jpeg());
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&bytes[..2]);
    let (mut at, mut jfif, mut scans) = (2, false, false);
    loop {
        let segment = segment(bytes, at).ok_or_else(Refusal::not_a_jpeg)?;
        match segment.marker {
            SOS => {
                scans = true;
                let end = scan_end(bytes, segment.end).ok_or_else(Refusal::not_a_jpeg)?;
                out.extend_from_slice(&bytes[segment.start..end]);
                at = end;
            }
            EOI if scans => {
                out.extend_from_slice(&[0xFF, EOI]);
                return Ok(out);
            }
            EOI => return Err(Refusal::not_a_jpeg()),
            _ => {
                keep(bytes, &segment, &mut jfif, &mut out);
                at = segment.end;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(marker: u8, payload: &[u8]) -> Vec<u8> {
        let length = u16::try_from(payload.len() + 2).unwrap();
        let mut out = vec![0xFF, marker];
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn sof(marker: u8, width: u16, height: u16) -> Vec<u8> {
        let mut payload = vec![8];
        payload.extend_from_slice(&height.to_be_bytes());
        payload.extend_from_slice(&width.to_be_bytes());
        payload.extend_from_slice(&[1, 1, 0x11, 0]);
        seg(marker, &payload)
    }

    /// What follows the header: a scan whose entropy-coded bytes hold a stuffed
    /// byte, a restart and a fill byte, the end marker and trailing bytes.
    fn scan() -> Vec<u8> {
        let mut out = seg(SOS, &[1, 1, 0, 0, 63, 0]);
        out.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56, 0xFF, 0xFF, EOI]);
        out.extend_from_slice(b"<script>alert(1)</script>");
        out
    }

    /// The scan as it is stored: nothing after the end marker.
    fn stored_scan() -> Vec<u8> {
        let mut out = scan();
        out.truncate(out.len() - b"<script>alert(1)</script>".len());
        out
    }

    fn jfif() -> Vec<u8> {
        seg(APP0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0")
    }

    fn icc() -> Vec<u8> {
        seg(APP2, b"ICC_PROFILE\0\x01\x01profile")
    }

    /// An Exif segment with a position and an embedded thumbnail, which is a JPEG
    /// of its own inside the payload.
    fn exif() -> Vec<u8> {
        let mut payload = b"Exif\0\0MM\0*GPSLatitude 51.9607 GPSLongitude 7.6261".to_vec();
        payload.extend_from_slice(&[0xFF, SOI, 0xFF, 0xDB, 0, 2, 0xFF, EOI]);
        seg(0xE1, &payload)
    }

    fn with_metadata() -> Vec<u8> {
        let mut out = vec![0xFF, SOI];
        out.extend(jfif());
        out.extend(exif());
        out.extend(seg(
            0xE1,
            b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>Jonas</x:xmpmeta>",
        ));
        out.extend(icc());
        out.extend(seg(0xE2, b"MPF\0second picture"));
        out.extend(seg(0xED, b"Photoshop 3.0\08BIM\x04\x04IPTC caption"));
        out.extend(seg(COM, b"taken in the cellar of Hauptstrasse 12"));
        out.extend(seg(0xDB, &[0; 65]));
        out.extend(sof(0xC0, 1600, 1200));
        out.extend(seg(0xC4, &[0; 20]));
        out.extend(scan());
        out
    }

    fn clean() -> Vec<u8> {
        let mut out = vec![0xFF, SOI];
        out.extend(jfif());
        out.extend(icc());
        out.extend(seg(0xDB, &[0; 65]));
        out.extend(sof(0xC0, 1600, 1200));
        out.extend(seg(0xC4, &[0; 20]));
        out.extend(stored_scan());
        out
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn the_frame_header_gives_width_and_height() {
        for marker in [0xC0, 0xC1] {
            let mut file = vec![0xFF, SOI];
            file.extend(jfif());
            file.extend(sof(marker, 1600, 1200));
            file.extend(scan());
            assert_eq!(
                frame(&file),
                Ok(Frame {
                    width: 1600,
                    height: 1200
                })
            );
        }
        assert_eq!(frame(&with_metadata()).unwrap().width, 1600);
        // The declared size is read, whatever it is: the caller holds it to the limits.
        let mut huge = vec![0xFF, SOI];
        huge.extend(sof(0xC0, 65_535, 65_535));
        assert_eq!(frame(&huge).unwrap().height, 65_535);
        // Fill bytes before a marker are skipped.
        let mut filled = vec![0xFF, SOI, 0xFF, 0xFF];
        filled.extend(sof(0xC0, 4, 3));
        assert_eq!(frame(&filled).unwrap().width, 4);
    }

    #[test]
    fn what_is_not_a_decodable_jpeg_has_no_frame() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let mut lossless = vec![0xFF, SOI];
        lossless.extend(sof(0xC3, 10, 10));
        let mut no_frame = vec![0xFF, SOI];
        no_frame.extend(jfif());
        no_frame.extend(scan());
        let mut truncated = vec![0xFF, SOI];
        truncated.extend(jfif());
        truncated.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 8, 0x04]);
        let mut short_frame = vec![0xFF, SOI];
        short_frame.extend(seg(0xC0, &[8, 0]));
        let mut bad_length = vec![0xFF, SOI];
        bad_length.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x01, 0xFF, 0xC0]);
        let mut hidden = vec![0xFF, SOI];
        for _ in 0..17 {
            hidden.extend(seg(0xE5, &vec![0; 65_533]));
        }
        hidden.extend(sof(0xC0, 10, 10));
        let cases: [&[u8]; 11] = [
            b"",
            &[0xFF],
            &[0xFF, SOI],
            &[0xFF, SOI, 0x00],
            png,
            &lossless,
            &no_frame,
            &truncated,
            &short_frame,
            &bad_length,
            &hidden,
        ];
        for file in cases {
            let refusal = frame(file).unwrap_err();
            assert_eq!(refusal.code.as_str(), "unsupported-file");
            assert_eq!(refusal.sentence, "Das ist kein JPEG-Foto.");
        }
    }

    #[test]
    fn stripping_removes_position_text_and_thumbnail_and_keeps_the_picture() {
        let stripped = strip_metadata(&with_metadata()).unwrap();
        assert_eq!(stripped, clean());
        for gone in [
            &b"Exif"[..],
            b"GPSLatitude",
            b"51.9607",
            b"xmpmeta",
            b"Jonas",
            b"MPF",
            b"Photoshop",
            b"IPTC",
            b"cellar",
        ] {
            assert!(
                !contains(&stripped, gone),
                "{}",
                String::from_utf8_lossy(gone)
            );
        }
        assert!(contains(&stripped, b"JFIF") && contains(&stripped, ICC));
        assert_eq!(frame(&stripped), frame(&with_metadata()));
        // The file ends with its end marker: what followed it is gone.
        assert!(stripped.ends_with(&[0xFF, EOI]));
        assert!(!contains(&stripped, b"script"));
    }

    #[test]
    fn a_progressive_frame_is_refused_by_name() {
        let mut file = vec![0xFF, SOI];
        file.extend(jfif());
        file.extend(sof(0xC2, 1600, 1200));
        file.extend(scan());
        let refusal = frame(&file).unwrap_err();
        assert_eq!(refusal.code.as_str(), "unsupported-file");
        assert_eq!(
            refusal.sentence,
            "Das Foto ist ein progressives JPEG. Angenommen werden nur Baseline-JPEGs."
        );
    }

    #[test]
    fn metadata_goes_wherever_it_stands() {
        // A thumbnail in the JFIF header and in its extension, a comment and an
        // application segment between two scans, and a second picture after the end.
        let mut header = b"JFIF\0\x01\x02\0\0\x01\0\x01\x01\x01".to_vec();
        header.extend_from_slice(b"RGB-THUMB");
        let mut file = vec![0xFF, SOI];
        file.extend(seg(APP0, &header));
        file.extend(seg(APP0, b"JFXX\0\x13THUMB-SECRET"));
        file.extend(seg(APP0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0second"));
        file.extend(sof(0xC0, 1600, 1200));
        file.extend(seg(SOS, &[1, 1, 0, 0, 0, 0]));
        file.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34]);
        file.extend(seg(COM, b"between the scans"));
        file.extend(seg(0xE1, b"Exif\0\0GPSLatitude"));
        file.extend(seg(0xC4, &[0; 20]));
        file.extend(seg(SOS, &[1, 1, 0, 1, 63, 0]));
        file.extend_from_slice(&[0x56, 0xFF, 0xD3, 0x78, 0xFF, EOI]);
        file.extend_from_slice(&[0xFF, SOI, 0xFF, 0xE1, 0, 4, b'M', b'P', 0xFF, EOI]);
        file.extend_from_slice(b"TRAILER-GPS-51.9607");

        let mut expected = vec![0xFF, SOI];
        expected.extend(jfif());
        expected.extend(sof(0xC0, 1600, 1200));
        expected.extend(seg(SOS, &[1, 1, 0, 0, 0, 0]));
        expected.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34]);
        expected.extend(seg(0xC4, &[0; 20]));
        expected.extend(seg(SOS, &[1, 1, 0, 1, 63, 0]));
        expected.extend_from_slice(&[0x56, 0xFF, 0xD3, 0x78, 0xFF, EOI]);
        let stripped = strip_metadata(&file).unwrap();
        assert_eq!(stripped, expected);
        for gone in [
            &b"THUMB"[..],
            b"between",
            b"GPSLatitude",
            b"TRAILER",
            b"second",
            b"MP",
        ] {
            assert!(
                !contains(&stripped, gone),
                "{}",
                String::from_utf8_lossy(gone)
            );
        }
        assert_eq!(strip_metadata(&stripped).unwrap(), stripped);
    }

    #[test]
    fn reserved_markers_go_before_the_first_scan_and_between_scans() {
        let mut markers: Vec<u8> = (0xF0..=0xFD).collect();
        markers.push(0xC8);
        for marker in markers {
            let mut file = vec![0xFF, SOI];
            file.extend(jfif());
            file.extend(seg(marker, b"RESERVED-BEFORE"));
            file.extend(sof(0xC0, 1600, 1200));
            file.extend(seg(SOS, &[1, 1, 0, 0, 0, 0]));
            file.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34]);
            file.extend(seg(marker, b"RESERVED-BETWEEN"));
            file.extend(seg(SOS, &[1, 1, 0, 1, 63, 0]));
            file.extend_from_slice(&[0x56, 0xFF, EOI]);

            let mut expected = vec![0xFF, SOI];
            expected.extend(jfif());
            expected.extend(sof(0xC0, 1600, 1200));
            expected.extend(seg(SOS, &[1, 1, 0, 0, 0, 0]));
            expected.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34]);
            expected.extend(seg(SOS, &[1, 1, 0, 1, 63, 0]));
            expected.extend_from_slice(&[0x56, 0xFF, EOI]);
            let stripped = strip_metadata(&file).unwrap();
            assert_eq!(stripped, expected, "{marker:#x}");
            assert!(!contains(&stripped, b"RESERVED"), "{marker:#x}");
        }
    }

    #[test]
    fn stripping_twice_changes_nothing_more() {
        let once = strip_metadata(&with_metadata()).unwrap();
        assert_eq!(strip_metadata(&once).unwrap(), once);
        assert_eq!(strip_metadata(&clean()).unwrap(), clean());
    }

    #[test]
    fn what_has_no_scan_or_no_end_is_not_stripped() {
        let mut no_scan = vec![0xFF, SOI];
        no_scan.extend(jfif());
        no_scan.extend(sof(0xC0, 10, 10));
        let mut ended = no_scan.clone();
        ended.extend_from_slice(&[0xFF, EOI]);
        let mut truncated = vec![0xFF, SOI];
        truncated.extend_from_slice(&[0xFF, 0xE1, 0xFF, 0xFF, 1, 2, 3]);
        let mut no_end = vec![0xFF, SOI];
        no_end.extend(sof(0xC0, 10, 10));
        no_end.extend(seg(SOS, &[1, 1, 0, 0, 63, 0]));
        no_end.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34]);
        let mut marker_in_data = no_end.clone();
        marker_in_data.extend_from_slice(&[0xFF, 0xE1, 0x34, 0xFF, EOI]);
        let cases: [&[u8]; 7] = [
            b"",
            b"GIF89a",
            &no_scan,
            &ended,
            &truncated,
            &no_end,
            &marker_in_data,
        ];
        for file in cases {
            assert_eq!(
                strip_metadata(file).unwrap_err().code.as_str(),
                "unsupported-file"
            );
        }
    }
}
