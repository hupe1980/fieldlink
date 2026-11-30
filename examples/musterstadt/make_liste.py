#!/usr/bin/env python3
"""Writes the sample list as liste.csv and liste.xlsx, with the standard library only.

The list is what a coordinator would export: 40 rows, German headers. Three rows have
a fault each (a postcode of four digits, a due day the calendar lacks, no order
number) and one valid row lies in a postcode no framework covers.

    python3 examples/musterstadt/make_liste.py

Both files are committed; running the script again writes the same bytes.
"""

import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

HEADERS = ["Auftragsnr.", "Straße", "Hausnr.", "PLZ", "Ort", "Kunde",
           "Zählernummer", "Zählwerke", "Fällig bis"]

# (postcode, street, house numbers). Hauptstraße 12 is one building with four meters.
STREETS = [
    ("48143", "Hauptstraße", ["12", "12", "12 a", "12", "12"]),
    ("48143", "Am Markt", ["1", "5", "7"]),
    ("48143", "Rosenstraße", ["8"]),
    ("48145", "Bahnhofstraße", ["2", "9", "11", "18-20"]),
    ("48145", "Gartenweg", ["4", "6"]),
    ("48147", "Lindenallee", ["15", "17", "33"]),
    ("48147", "Kanalstraße", ["21", "23", "40"]),
    ("48149", "Schulstraße", ["5", "9", "10"]),
    ("48149", "Mühlenweg", ["2", "2 b"]),
    ("48149", "Kirchplatz", ["1", "6"]),
    ("48151", "Wiesengrund", ["13", "19", "24"]),
    ("48151", "Am Stadtgraben", ["7", "30", "31"]),
    ("48151", "Goethestraße", ["44"]),
    ("48151", "Uhlandstraße", ["16"]),
]

CUSTOMERS = [
    "A. Albers", "B. Brinkmann", "C. Czerny", "D. Dierkes", "E. Engelke", "F. Feldhaus",
    "G. Grothues", "H. Hülsmann", "I. Ihlenfeld", "J. Jostmeier", "K. Kleine-Bley",
    "L. Lütke Wöstmann", "M. Möllers", "N. Niehues", "O. Overkamp", "P. Pohlschröder",
    "Q. Quante", "R. Rüschoff", "S. Schulze Dieckhoff", "T. Tenbrink", "U. Uphoff",
    "V. Vennemann", "W. Wüllner", "X. Xanten", "Y. Yilmaz", "Z. Zumbusch",
    "A. Averbeck", "B. Böckmann", "C. Cordes", "D. Deitermann", "E. Eilers", "F. Frönd",
    "G. Große Kleimann", "H. Hagedorn", "I. Isfort", "J. Jürgens", "K. Kortmann",
    "L. Lohmann", "M. Mersmann", "N. Naber",
]

DUE = ["15.12.2026", "18.12.2026", "15.01.2027", "22.01.2027", "31.01.2027"]


def rows():
    """The 40 rows below the header; spreadsheet row n is rows()[n - 2]."""
    sites = [(code, street, number) for code, street, numbers in STREETS for number in numbers]
    # 36 covered sites; rows 12, 23 and 31 reuse a street, row 38 lies outside.
    extra = {
        12: ("4814", "Hauptstraße", "31"),
        23: ("48145", "Bahnhofstraße", "25"),
        31: ("48147", "Lindenallee", "41"),
        38: ("48231", "Dorfstraße", "5"),
    }
    out = []
    covered = iter(sites)
    for index in range(40):
        number = index + 2
        code, street, house = extra[number] if number in extra else next(covered)
        out.append([
            "" if number == 31 else f"PM-{4711 + index}",
            street,
            house,
            code,
            "Warendorf" if number == 38 else "Musterstadt",
            CUSTOMERS[index],
            f"1ESY1160{123456 + index * 7919 % 800000:06d}",
            "1.8.1, 1.8.2" if index % 3 == 1 else "",
            "31.02.2027" if number == 23 else DUE[index % len(DUE)],
        ])
    assert next(covered, None) is None
    return out


def write_csv(path, table):
    """Semicolons, CRLF, Windows-1252: what German Excel saves as CSV."""
    def cell(text):
        return '"' + text.replace('"', '""') + '"' if any(c in text for c in ';"\r\n') else text
    text = "".join(";".join(cell(c) for c in row) + "\r\n" for row in table)
    path.write_bytes(text.encode("cp1252"))


def column(index):
    return chr(ord("A") + index)


def write_xlsx(path, table):
    """One sheet; the postcodes are numbers, as Excel stores a column of digits."""
    plz = HEADERS.index("PLZ")
    lines = []
    for r, row in enumerate(table, start=1):
        cells = []
        for c, text in enumerate(row):
            ref = f"{column(c)}{r}"
            # Row 12 keeps its postcode as text: a number would get its zeros back.
            if c == plz and r > 1 and r != 12:
                cells.append(f'<c r="{ref}"><v>{int(text)}</v></c>')
            elif text:
                cells.append(f'<c r="{ref}" t="inlineStr"><is><t>{escape(text)}</t></is></c>')
        lines.append(f'<row r="{r}">{"".join(cells)}</row>')
    main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    pkg = "http://schemas.openxmlformats.org/package/2006"
    parts = {
        "[Content_Types].xml":
            f'<Types xmlns="{pkg}/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            '</Types>',
        "_rels/.rels":
            f'<Relationships xmlns="{pkg}/relationships">'
            f'<Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>',
        "xl/workbook.xml":
            f'<workbook xmlns="{main}" xmlns:r="{rel}">'
            '<sheets><sheet name="Turnuswechsel" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels":
            f'<Relationships xmlns="{pkg}/relationships">'
            f'<Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/>'
            '</Relationships>',
        "xl/worksheets/sheet1.xml":
            f'<worksheet xmlns="{main}"><sheetData>{"".join(lines)}</sheetData></worksheet>',
    }
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, body in parts.items():
            # A fixed time, so that the file is the same bytes on every run.
            info = zipfile.ZipInfo(name, date_time=(2026, 11, 19, 8, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            xml = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' + body
            archive.writestr(info, xml.encode("utf-8"))


def main():
    here = Path(__file__).resolve().parent
    table = [HEADERS] + rows()
    write_csv(here / "liste.csv", table)
    write_xlsx(here / "liste.xlsx", table)
    mixed = here.parent / "field-work"
    typed = [HEADERS + ["Auftragstyp"]] + [row + ["zaehlerwechsel"] for row in table[1:]]
    write_csv(mixed / "liste.csv", typed)
    write_xlsx(mixed / "liste.xlsx", typed)
    print(f"wrote {len(table) - 1} rows to both sample directories")


if __name__ == "__main__":
    main()
