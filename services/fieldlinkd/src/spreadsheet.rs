//! Reading an uploaded spreadsheet into rows of text: delimited text as German
//! office software writes it, and `.xlsx`. What a file is, is decided by its
//! content; every limit is checked before or while reading.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};

use calamine::{DataRef, Reader, SheetVisible, Xlsx};
use fieldlink_core::explain;
use fieldlink_core::limits::{
    MAX_CELL_CHARS, MAX_DECOMPRESSED_BYTES, MAX_SHEET_COLUMNS, MAX_SHEET_ROWS, MAX_UPLOAD_BYTES,
};
use fieldlink_core::sheet::{Row, normalise_header};
use fieldlink_service::{Problem, ProblemCode};

/// A spreadsheet as rows of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// The headers: the first row that is not empty.
    pub headers: Vec<String>,
    /// The rows below it, numbered as the spreadsheet shows them.
    pub rows: Vec<Row>,
}

fn limit(detail: String) -> Problem {
    Problem::new(ProblemCode::Limit, detail)
}

fn unsupported() -> Problem {
    Problem::new(ProblemCode::UnsupportedFile, explain::not_a_spreadsheet())
}

/// Collects rows under the limits: the header is the first row that is not empty,
/// empty rows at the end are dropped, an empty row in between stays.
#[derive(Default)]
struct Builder {
    headers: Option<Vec<String>>,
    rows: Vec<Row>,
    /// Empty rows seen since the last row with content, by their numbers.
    pending: Vec<u32>,
}

impl Builder {
    fn push(
        &mut self,
        number: u32,
        mut cells: Vec<String>,
        numeric: BTreeSet<usize>,
    ) -> Result<(), Problem> {
        while cells.last().is_some_and(|cell| cell.trim().is_empty()) {
            cells.pop();
        }
        if cells.len() > MAX_SHEET_COLUMNS {
            return Err(limit(explain::too_many_columns()));
        }
        if cells
            .iter()
            .any(|cell| cell.len() > MAX_CELL_CHARS && cell.chars().count() > MAX_CELL_CHARS)
        {
            return Err(limit(explain::cell_too_long(number as usize)));
        }
        if cells.is_empty() {
            // Before the header an empty row is nothing; after it, it waits for content.
            if self.headers.is_some() {
                self.pending.push(number);
            }
        } else if self.headers.is_none() {
            self.headers = Some(
                cells
                    .into_iter()
                    .map(|cell| cell.trim().to_owned())
                    .collect(),
            );
        } else {
            for empty in std::mem::take(&mut self.pending) {
                self.rows.push(Row {
                    number: empty,
                    ..Row::default()
                });
            }
            self.rows.push(Row {
                number,
                cells,
                numeric,
            });
        }
        // The header counts as a row; rows that only wait count too, so a file of
        // nothing but separators cannot grow without bound.
        if 1 + self.rows.len() + self.pending.len() > MAX_SHEET_ROWS {
            return Err(limit(explain::too_many_rows()));
        }
        Ok(())
    }

    fn finish(self) -> Result<Sheet, Problem> {
        let headers = self
            .headers
            .ok_or_else(|| Problem::invalid(explain::no_header()))?;
        let mut seen = BTreeSet::new();
        for header in headers.iter().filter(|header| !header.is_empty()) {
            if !seen.insert(normalise_header(header)) {
                return Err(Problem::invalid(explain::duplicate_header(header)));
            }
        }
        Ok(Sheet {
            headers,
            rows: self.rows,
        })
    }
}

/// Reads an upload: a workbook if it is a zip archive, delimited text otherwise.
pub fn read(bytes: &[u8]) -> Result<Sheet, Problem> {
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(limit(explain::upload_too_large()));
    }
    if bytes.starts_with(b"PK\x03\x04") {
        workbook(bytes)
    } else {
        delimited(bytes)
    }
}

/// The separator that occurs most often in the first line outside quotes.
fn separator(text: &str) -> Option<u8> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let mut counts = [(b';', 0_usize), (b'\t', 0), (b',', 0)];
    let mut quoted = false;
    for byte in line.bytes() {
        if byte == b'"' {
            quoted = !quoted;
        } else if !quoted {
            for (candidate, count) in &mut counts {
                if byte == *candidate {
                    *count += 1;
                }
            }
        }
    }
    let (best, count) = counts.into_iter().max_by_key(|(_, count)| *count)?;
    (count > 0).then_some(best)
}

#[allow(clippy::naive_bytecount, reason = "a few megabytes, once per upload")]
fn line_breaks(bytes: &[u8]) -> usize {
    bytes.iter().filter(|byte| **byte == b'\n').count()
}

fn delimited(bytes: &[u8]) -> Result<Sheet, Problem> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => std::borrow::Cow::Borrowed(text),
        // What German Excel writes when it is not asked for UTF-8.
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0,
    };
    // Text has no control characters but tabs and line ends; a picture or a PDF does.
    let binary = text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'));
    if binary {
        return Err(unsupported());
    }
    if text.trim().is_empty() {
        return Err(Problem::invalid(explain::no_header()));
    }
    let separator = separator(&text).ok_or_else(unsupported)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(separator)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut builder = Builder::default();
    // A spreadsheet numbers a row by the lines before it, where a line break inside
    // quotes is no line: count the breaks up to the record and take those of
    // earlier cells away.
    let raw = text.as_bytes();
    let (mut counted_to, mut breaks, mut quoted_breaks) = (0_usize, 0_usize, 0_usize);
    let mut record = csv::StringRecord::new();
    while reader.read_record(&mut record).map_err(|_| unsupported())? {
        let offset = record.position().map_or(0, csv::Position::byte);
        let mut start = usize::try_from(offset).unwrap_or(usize::MAX).min(raw.len());
        // The reader may still stand on the line end before the record.
        while raw
            .get(start)
            .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
        {
            start += 1;
        }
        if start > counted_to {
            breaks += line_breaks(&raw[counted_to..start]);
            counted_to = start;
        }
        let number = u32::try_from(1 + breaks - quoted_breaks.min(breaks)).unwrap_or(u32::MAX);
        let cells: Vec<String> = record.iter().map(str::to_owned).collect();
        quoted_breaks += cells
            .iter()
            .map(|cell| cell.matches('\n').count())
            .sum::<usize>();
        builder.push(number, cells, BTreeSet::new())?;
    }
    builder.finish()
}

/// Refuses an archive that expands beyond the limit, by expanding it into nothing:
/// the sizes an archive states about itself are not believed.
fn expand_within_limit(bytes: &[u8]) -> Result<(), Problem> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| unsupported())?;
    let mut left = MAX_DECOMPRESSED_BYTES;
    let mut buffer = vec![0_u8; 64 * 1024];
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| unsupported())?;
        loop {
            let read = file.read(&mut buffer).map_err(|_| unsupported())?;
            if read == 0 {
                break;
            }
            left = left
                .checked_sub(read as u64)
                .ok_or_else(|| limit(explain::decompressed_too_large()))?;
        }
    }
    Ok(())
}

/// A number as a spreadsheet shows it: whole numbers without a fraction, and a
/// number too long to be exact in the notation that says so.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the value is whole and below 1e15"
)]
fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    if value.fract() == 0.0 {
        // Beyond fifteen digits the file no longer holds the number that was typed.
        let text = format!("{value:E}");
        let (mantissa, exponent) = text.split_once('E').unwrap_or((&text, "0"));
        return format!("{}E+{exponent}", mantissa.replace('.', ","));
    }
    format!("{value}")
}

/// A date cell as `YYYY-MM-DD`; with a time of day, that follows after a space.
#[allow(
    clippy::cast_possible_truncation,
    reason = "serial days and seconds of a day are small"
)]
fn date(serial: f64) -> String {
    let days = serial.floor();
    let seconds = ((serial - days) * 86_400.0).round() as i64;
    // Day 0 of a workbook is 30 December 1899.
    let day = time::Date::from_calendar_date(1899, time::Month::December, 30)
        .ok()
        .and_then(|epoch| epoch.checked_add(time::Duration::days(days as i64)));
    let Some(day) = day else {
        return number(serial);
    };
    let date = format!(
        "{:04}-{:02}-{:02}",
        day.year(),
        u8::from(day.month()),
        day.day()
    );
    if seconds == 0 {
        date
    } else {
        format!("{date} {:02}:{:02}", seconds / 3600, seconds % 3600 / 60)
    }
}

fn workbook(bytes: &[u8]) -> Result<Sheet, Problem> {
    expand_within_limit(bytes)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(|_| unsupported())?;
    let name = book
        .sheets_metadata()
        .iter()
        .find(|sheet| sheet.visible == SheetVisible::Visible)
        .map(|sheet| sheet.name.clone())
        .ok_or_else(unsupported)?;
    let mut cells = book
        .worksheet_cells_reader(&name)
        .map_err(|_| unsupported())?;
    let mut builder = Builder::default();
    let mut current: Option<(u32, Vec<String>, BTreeSet<usize>)> = None;
    while let Some(cell) = cells.next_cell().map_err(|_| unsupported())? {
        let (row, column) = cell.get_position();
        let column = column as usize;
        if column >= MAX_SHEET_COLUMNS || row as usize >= MAX_SHEET_ROWS * 2 {
            let detail = if column >= MAX_SHEET_COLUMNS {
                explain::too_many_columns()
            } else {
                explain::too_many_rows()
            };
            return Err(limit(detail));
        }
        let (text, numeric) = match cell.get_value() {
            DataRef::Int(value) => (value.to_string(), true),
            DataRef::Float(value) => (number(*value), true),
            DataRef::String(text) | DataRef::DateTimeIso(text) | DataRef::DurationIso(text) => {
                (text.clone(), false)
            }
            DataRef::SharedString(text) => ((*text).to_owned(), false),
            DataRef::Bool(flag) => (if *flag { "WAHR" } else { "FALSCH" }.to_owned(), false),
            DataRef::DateTime(at) if at.is_datetime() => (date(at.as_f64()), false),
            DataRef::DateTime(at) => (number(at.as_f64()), true),
            DataRef::Error(_) | DataRef::Empty => continue,
        };
        if current
            .as_ref()
            .is_some_and(|(number, _, _)| *number != row + 1)
            && let Some((number, cells, numeric)) = current.take()
        {
            // The rows a file leaves out between two rows are empty rows.
            let gap = (number + 1)..(row + 1);
            builder.push(number, cells, numeric)?;
            for empty in gap {
                builder.push(empty, Vec::new(), BTreeSet::new())?;
            }
        }
        let (_, cells, numerics) =
            current.get_or_insert_with(|| (row + 1, Vec::new(), BTreeSet::new()));
        if cells.len() <= column {
            cells.resize(column + 1, String::new());
        }
        cells[column] = text;
        if numeric {
            numerics.insert(column);
        }
    }
    if let Some((number, cells, numeric)) = current {
        builder.push(number, cells, numeric)?;
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::io::Write as _;

    use super::*;

    fn code(result: Result<Sheet, Problem>) -> (&'static str, String) {
        let problem = result.unwrap_err();
        (problem.code().as_str(), problem.detail().to_owned())
    }

    fn cells(row: &Row) -> Vec<&str> {
        row.cells.iter().map(String::as_str).collect()
    }

    /// A workbook of one sheet whose XML is `sheet`.
    fn xlsx(sheet: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let parts: [(&str, &[u8]); 5] = [
            ("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#),
            ("_rels/.rels", br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
            ("xl/workbook.xml", br#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Liste" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
            ("xl/worksheets/sheet1.xml", sheet),
        ];
        for (name, content) in parts {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn sheet_xml(rows: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
        )
        .into_bytes()
    }

    #[test]
    fn german_excel_text_is_read_as_it_is_written() {
        // Windows-1252, semicolons, CRLF, a quoted cell with a semicolon and a line break.
        let bytes = b"Auftragsnr.;Stra\xDFe;PLZ\r\nPM-1;\"Am Markt; Hof\r\nHinten\";48143\r\n;;\r\nPM-3;Hauptstra\xDFe;48145\r\n;;\r\n\r\n";
        let sheet = read(bytes).unwrap();
        assert_eq!(sheet.headers, ["Auftragsnr.", "Straße", "PLZ"]);
        assert_eq!(sheet.rows.len(), 3);
        assert_eq!(
            cells(&sheet.rows[0]),
            ["PM-1", "Am Markt; Hof\r\nHinten", "48143"]
        );
        // The row after a quoted line break keeps the number a spreadsheet shows.
        assert_eq!((sheet.rows[1].number, sheet.rows[1].cells.len()), (3, 0));
        assert_eq!(
            (sheet.rows[2].number, cells(&sheet.rows[2])),
            (4, vec!["PM-3", "Hauptstraße", "48145"])
        );

        let utf8 = "\u{feff}Auftrag,Straße\nPM-1,\"Weg, links\"\n".as_bytes();
        let sheet = read(utf8).unwrap();
        assert_eq!(sheet.headers, ["Auftrag", "Straße"]);
        assert_eq!(cells(&sheet.rows[0]), ["PM-1", "Weg, links"]);
        let tabs = read(b"Auftrag\tPLZ\nPM-1\t48143\n").unwrap();
        assert_eq!(cells(&tabs.rows[0]), ["PM-1", "48143"]);
        // Rows above the header are skipped and counted.
        let late = read(b";;\r\n\r\nAuftrag;PLZ\r\nPM-1;48143\r\n").unwrap();
        assert_eq!((late.headers.len(), late.rows[0].number), (2, 4));
    }

    #[test]
    fn what_is_no_spreadsheet_is_refused_by_its_content() {
        for bytes in [
            &b"%PDF-1.7\n\x00\x01\x02 binary"[..],
            b"\x89PNG\r\n\x1a\n",
            b"Nur ein Satz ohne Spalten.\n",
            b"PK\x03\x04 not really a zip",
        ] {
            let (code, detail) = code(read(bytes));
            assert_eq!(code, "unsupported-file");
            assert!(detail.contains("CSV aus Excel und XLSX"));
        }
        assert_eq!(code(read(b"")).1, explain::no_header());
        assert_eq!(code(read(b"\r\n \r\n")).0, "invalid-input");
        let (code, detail) = code(read(b"PLZ;Ort;plz\r\n1;2;3\r\n"));
        assert_eq!(code, "invalid-input");
        assert!(detail.contains("„plz“"), "{detail}");
        // Columns without a header are not each other's double.
        assert!(read(b"PLZ;;;Ort\r\n1;2;3;4\r\n").is_ok());
    }

    #[test]
    fn each_limit_is_named_while_reading() {
        let mut rows = String::from("Auftrag;PLZ\r\n");
        for n in 0..19_999 {
            let _ = write!(rows, "PM-{n};48143\r\n");
        }
        assert_eq!(read(rows.as_bytes()).unwrap().rows.len(), 19_999);
        rows.push_str("PM-x;48143\r\n");
        let (limit, detail) = code(read(rows.as_bytes()));
        assert_eq!(limit, "limit");
        assert!(detail.contains("20.000 Zeilen"), "{detail}");

        let wide = format!("{}\r\n", vec!["a"; 61].join(";"));
        assert!(code(read(wide.as_bytes())).1.contains("60 Spalten"));
        let long = format!("Auftrag;Name\r\nPM-1;{}\r\n", "ä".repeat(501));
        let (limit, detail) = code(read(long.as_bytes()));
        assert_eq!(limit, "limit");
        assert!(
            detail.contains("Zeile 2") && detail.contains("500 Zeichen"),
            "{detail}"
        );
        assert!(read(format!("Auftrag;Name\r\nPM-1;{}\r\n", "ä".repeat(500)).as_bytes()).is_ok());

        let big = vec![b';'; MAX_UPLOAD_BYTES + 1];
        assert!(code(read(&big)).1.contains("20 MB"));
    }

    #[test]
    fn a_compressed_bomb_is_refused_without_being_held_in_memory() {
        // 201 MB of spaces compress to a few hundred kilobytes.
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "xl/worksheets/sheet1.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        let chunk = vec![b' '; 1024 * 1024];
        for _ in 0..201 {
            zip.write_all(&chunk).unwrap();
        }
        let bomb = zip.finish().unwrap().into_inner();
        assert!(bomb.len() < 1024 * 1024, "{}", bomb.len());
        let (limit, detail) = code(read(&bomb));
        assert_eq!(limit, "limit");
        assert!(detail.contains("200 MB"), "{detail}");
    }

    #[test]
    fn a_workbook_is_read_as_its_cells_show() {
        let book = xlsx(&sheet_xml(
            r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Auftragsnr.</t></is></c><c r="B1" t="inlineStr"><is><t>PLZ</t></is></c><c r="C1" t="inlineStr"><is><t>Zähler</t></is></c></row>
               <row r="2"><c r="A2" t="inlineStr"><is><t>PM-1</t></is></c><c r="B2"><v>4109</v></c><c r="C2"><v>12345678901234567890</v></c></row>
               <row r="4"><c r="A4" t="inlineStr"><is><t>PM-3</t></is></c><c r="B4"><v>48143.0</v></c><c r="C4"><v>1.5</v></c></row>"#,
        ));
        let sheet = read(&book).unwrap();
        assert_eq!(sheet.headers, ["Auftragsnr.", "PLZ", "Zähler"]);
        assert_eq!(sheet.rows.len(), 3);
        // A number is shown without a fraction; one that lost digits says so.
        assert_eq!(
            cells(&sheet.rows[0]),
            ["PM-1", "4109", "1,2345678901234567E+19"]
        );
        assert!(sheet.rows[0].numeric.contains(&1) && !sheet.rows[0].numeric.contains(&0));
        assert_eq!((sheet.rows[1].number, sheet.rows[1].cells.len()), (3, 0));
        assert_eq!(
            (sheet.rows[2].number, cells(&sheet.rows[2])),
            (4, vec!["PM-3", "48143", "1.5"])
        );
    }

    #[test]
    fn numbers_and_dates_are_shown_as_a_spreadsheet_shows_them() {
        assert_eq!(number(1067.0), "1067");
        assert_eq!(number(-3.0), "-3");
        assert_eq!(number(1.23e15), "1,23E+15");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(date(46_418.0), "2027-01-31");
        assert_eq!(date(46_418.75), "2027-01-31 18:00");
    }
}
