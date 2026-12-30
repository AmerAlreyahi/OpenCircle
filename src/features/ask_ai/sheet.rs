//! A table as other apps take it (R-22): HTML and tab-separated text for the
//! clipboard, and a small `.xlsx`. No cell ever becomes a formula: the table
//! is the model's reading of whatever was on screen.
use std::fmt::Write as _;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// A table's cells as text, the header row first.
pub type Rows = Vec<Vec<String>>;

/// The tables of a Markdown answer, in order.
pub fn tables(markdown: &str) -> Vec<Rows> {
    let (mut tables, mut cell) = (Vec::<Rows>::new(), None::<String>);
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
        let rows = tables.last_mut();
        match event {
            Event::Start(Tag::Table(_)) => tables.push(Vec::new()),
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(rows) = rows {
                    rows.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => cell = Some(String::new()),
            Event::End(TagEnd::TableCell) => {
                let row = rows.and_then(|r| r.last_mut());
                if let (Some(row), Some(cell)) = (row, cell.take()) {
                    row.push(cell);
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some(cell) = &mut cell {
                    cell.push_str(&text);
                }
            }
            _ => {}
        }
    }
    tables
}

/// `-12`, `4`, `180.00`: what a sheet may take as a number (no leading zeros or
/// long digit runs: those are codes, and a number would change them).
fn number(cell: &str) -> bool {
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let (whole, part) = match digits.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (digits, None),
    };
    let all = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    all(whole)
        && part.is_none_or(all)
        && (whole == "0" || !whole.starts_with('0'))
        && whole.len() + part.map_or(0, str::len) <= 15
}

/// A cell on one line, without control characters (`guarded` must see what is written).
fn flat(cell: &str) -> String {
    let line = cell.replace(['\t', '\r', '\n'], " ");
    let line: String = line.chars().filter(|c| !c.is_control()).collect();
    line.trim().to_string()
}

/// A pasted cell starting with `= + - @` is a formula to Excel and Sheets: a
/// quote in front keeps it text (a number such as `-5` stays as it is).
fn guarded(cell: &str) -> String {
    let cell = flat(cell);
    match cell.starts_with(['=', '+', '-', '@']) && !number(&cell) {
        true => format!("'{cell}"),
        false => cell,
    }
}

fn escape(text: &str) -> String {
    // (XML and HTML alike; control characters may not be in an XML file at all)
    text.chars()
        .filter(|c| !c.is_control())
        .fold(String::new(), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
            out
        })
}

/// Tab-separated, a row a line.
pub fn tsv(rows: &[Vec<String>]) -> String {
    let line = |row: &Vec<String>| {
        row.iter()
            .map(|c| guarded(c))
            .collect::<Vec<_>>()
            .join("\t")
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// An HTML table (Excel and Sheets paste it as cells).
pub fn html(rows: &[Vec<String>]) -> String {
    let mut out = String::from("<table>");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            let safe = guarded(cell);
            // (`@`: Excel's text format)
            let style = match safe.starts_with('\'') {
                true => " style=\"mso-number-format:'\\@'\"",
                false => "",
            };
            let _ = write!(out, "<td{style}>{}</td>", escape(&safe));
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out
}

/// The sheet's XML: numbers as numbers, all else as inline strings (never `<f>`).
fn sheet(rows: &[Vec<String>]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData>",
    );
    for row in rows {
        out.push_str("<row>");
        for cell in row {
            let cell = flat(cell);
            let _ = match number(&cell) {
                true => write!(out, "<c><v>{cell}</v></c>"),
                false => write!(
                    out,
                    "<c t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    escape(&cell)
                ),
            };
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    out
}

const TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";

const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";

const BOOK: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";

const BOOK_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";

/// The `.xlsx` of `rows`: a zip of five XML parts.
pub fn xlsx(rows: &[Vec<String>]) -> Vec<u8> {
    let sheet = sheet(rows);
    zip(&[
        ("[Content_Types].xml", TYPES),
        ("_rels/.rels", RELS),
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", BOOK_RELS),
        ("xl/worksheets/sheet1.xml", &sheet),
    ])
}

/// A zip with its files stored as they are (a table is a few KB: no need to
/// compress, and no zip crate for it).
pub(super) fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    let u16s = |out: &mut Vec<u8>, values: &[u16]| {
        values.iter().for_each(|v| out.extend(v.to_le_bytes()));
    };
    let u32s = |out: &mut Vec<u8>, values: &[u32]| {
        values.iter().for_each(|v| out.extend(v.to_le_bytes()));
    };
    for (name, data) in files {
        let at = out.len() as u32;
        let mut crc = flate2::Crc::new();
        crc.update(data.as_bytes());
        let size = data.len() as u32;
        let name_len = name.len() as u16;
        // version, flags, stored, time, date (1980-01-01)
        let common = [20, 0, 0, 0, 0x21];
        u32s(&mut out, &[0x0403_4b50]);
        u16s(&mut out, &common);
        u32s(&mut out, &[crc.sum(), size, size]);
        u16s(&mut out, &[name_len, 0]);
        out.extend(name.as_bytes());
        out.extend(data.as_bytes());
        u32s(&mut index, &[0x0201_4b50]);
        u16s(&mut index, &[20]);
        u16s(&mut index, &common);
        u32s(&mut index, &[crc.sum(), size, size]);
        // name, extra, comment, disk, internal attributes
        u16s(&mut index, &[name_len, 0, 0, 0, 0]);
        u32s(&mut index, &[0, at]);
        index.extend(name.as_bytes());
    }
    let (start, length, count) = (out.len() as u32, index.len() as u32, files.len() as u16);
    out.extend(index);
    u32s(&mut out, &[0x0605_4b50]);
    u16s(&mut out, &[0, 0, count, count]);
    u32s(&mut out, &[length, start]);
    u16s(&mut out, &[0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(cells: &[&[&str]]) -> Vec<Vec<String>> {
        cells
            .iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect()
    }

    #[test]
    fn r22_no_cell_becomes_a_formula_and_numbers_stay_numbers() {
        let table = rows(&[
            &["Item", "Total"],
            &["=HYPERLINK(\"x\")", "-5.00"],
            &["+1+cmd", "@SUM"],
            &[" =A1", "007"],
        ]);
        assert_eq!(
            tsv(&table),
            "Item\tTotal\n'=HYPERLINK(\"x\")\t-5.00\n'+1+cmd\t'@SUM\n'=A1\t007"
        );
        let html = html(&table);
        assert!(html.contains("'=HYPERLINK(&quot;x&quot;)</td>"), "{html}");
        // (a control character in front hides no formula)
        let hidden = rows(&[&["\u{1}=A1", " \u{1} =A1"]]);
        assert_eq!(tsv(&hidden), "'=A1\t'=A1");
        assert_eq!(super::html(&hidden).matches("'=A1").count(), 2);
        assert!(!html.contains(">=") && !html.contains(">@"), "{html}");
        let xml = sheet(&table);
        assert!(!xml.contains("<f>"), "{xml}");
        assert!(xml.contains("<v>-5.00</v>"), "{xml}");
        assert!(xml.contains(">007</t>"), "a code stays text: {xml}");
    }

    #[test]
    fn r22_an_answers_tables_are_read_as_cells() {
        let answer = "Here:\n\n| Item | **Total** |\n|---|--:|\n| `Desk` lamp | 180.00 |\n\nAnd\n\n|a|\n|-|\n|=1|\n";
        assert_eq!(
            tables(answer),
            [
                rows(&[&["Item", "Total"], &["Desk lamp", "180.00"]]),
                rows(&[&["a"], &["=1"]]),
            ]
        );
        assert!(tables("no table | here").is_empty());
    }

    /// The zip reads back: every part where the directory says, its CRC right.
    #[test]
    fn r22_the_xlsx_is_a_whole_zip() {
        let file = xlsx(&rows(&[&["a<b", "4"]]));
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        let half = |at: usize| u16::from_le_bytes(file[at..at + 2].try_into().unwrap());
        let end = file.len() - 22;
        assert_eq!(word(end), 0x0605_4b50);
        assert_eq!(half(end + 10), 5);
        let mut at = word(end + 16) as usize;
        let mut names = Vec::new();
        for _ in 0..5 {
            assert_eq!(word(at), 0x0201_4b50);
            let (crc, size) = (word(at + 16), word(at + 20) as usize);
            let (name, local) = (half(at + 28) as usize, word(at + 42) as usize);
            names.push(String::from_utf8(file[at + 46..at + 46 + name].to_vec()).unwrap());
            assert_eq!(word(local), 0x0403_4b50);
            let data = local + 30 + name;
            let mut sum = flate2::Crc::new();
            sum.update(&file[data..data + size]);
            assert_eq!(sum.sum(), crc);
            at += 46 + name;
        }
        assert_eq!(names[4], "xl/worksheets/sheet1.xml");
    }
}
