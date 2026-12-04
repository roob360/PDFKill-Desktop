//! Penulis `.xlsx` minimal: ZIP tanpa kompresi berisi XML SpreadsheetML.
//!
//! Calibri 11, kepala hijau tua berhuruf putih, data hanya bergaris datar tipis dengan baris
//! selang-seling, baris total berlatar hijau muda dan garis atas tebal, tanpa warna biru, rumus
//! hidup dengan nilai hasil ikut disimpan, baris kepala beku dan berfilter, cetak A4 lanskap
//! selebar satu halaman. Garis kisi dimatikan.

use serde::Serialize;

#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    Head,
    Text,
    No,
    Date,
    Int,
    Dec,
    Pct,
    TotText,
    TotInt,
    TotPct,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cell {
    pub v: Value,
    pub s: Style,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub f: Option<String>,
}

impl Cell {
    pub fn text(text: impl Into<String>, s: Style) -> Self {
        Self {
            v: Value::Text(text.into()),
            s,
            f: None,
        }
    }

    pub fn number(number: f64, s: Style) -> Self {
        Self {
            v: Value::Number(number),
            s,
            f: None,
        }
    }

    pub fn formula(mut self, formula: impl Into<String>) -> Self {
        self.f = Some(formula.into());
        self
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    /// Lebar kolom dalam satuan karakter Excel.
    pub widths: Vec<f64>,
    /// Tinggi baris kepala (pt).
    pub head_height: f64,
    /// Jumlah kolom yang dibekukan; baris kepala selalu beku.
    pub freeze_columns: usize,
    /// Rentang filter, mis. "A1:E9".
    pub filter: String,
}

/// "A", "B", ... "AA".
pub fn column(index: usize) -> String {
    let mut name = String::new();
    let mut n = index + 1;
    while n > 0 {
        name.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    name
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Karakter kendali tidak boleh ada di XML.
            c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

const HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// (format angka, rata, huruf, isi, bingkai) menurut urutan `Style`. Huruf: 0 biasa, 1 tebal,
/// 2 tebal putih. Isi: 0 tanpa, 2 kepala hijau, 3 baris selang-seling, 4 baris total.
/// Sepuluh gaya pertama adalah `Style`; sisanya adalah gaya data (`Text` sampai `Pct`)
/// dengan isi selang-seling, dipakai pada baris data genap.
const STYLES: [(u32, &str, u8, u8, usize); 16] = [
    (0, "center", 2, 2, 2),
    (0, "left", 0, 0, 1),
    (0, "center", 0, 0, 1),
    (164, "center", 0, 0, 1),
    (3, "right", 0, 0, 1),
    (4, "right", 0, 0, 1),
    (10, "right", 0, 0, 1),
    (0, "left", 1, 4, 3),
    (3, "right", 1, 4, 3),
    (10, "right", 1, 4, 3),
    (0, "left", 0, 3, 1),
    (0, "center", 0, 3, 1),
    (164, "center", 0, 3, 1),
    (3, "right", 0, 3, 1),
    (4, "right", 0, 3, 1),
    (10, "right", 0, 3, 1),
];

/// Gaya yang dipakai sel: data pada baris genap (dihitung dari kepala) bergaris selang-seling.
fn style_of(style: Style, row: usize) -> usize {
    let n = style as usize;
    if (1..=6).contains(&n) && row >= 2 && row.is_multiple_of(2) {
        n + 9
    } else {
        n
    }
}

fn styles_xml() -> String {
    // Hijau tua untuk kepala dan garis tebal; garis data hanya datar dan sangat tipis.
    let (green, line) = ("FF1F4E3D", "FFD9D9D9");
    let side = |name: &str, kind: &str, tint: &str| {
        format!(r#"<{name} style="{kind}"><color rgb="{tint}"/></{name}>"#)
    };
    let bare = |name: &str| format!("<{name}/>");
    let borders = [
        "<border><left/><right/><top/><bottom/><diagonal/></border>".to_owned(),
        // data: hanya garis bawah tipis
        format!(
            "<border>{}{}{}{}<diagonal/></border>",
            bare("left"),
            bare("right"),
            bare("top"),
            side("bottom", "thin", line)
        ),
        // kepala: garis bawah tebal
        format!(
            "<border>{}{}{}{}<diagonal/></border>",
            bare("left"),
            bare("right"),
            bare("top"),
            side("bottom", "medium", green)
        ),
        // total: garis atas tebal
        format!(
            "<border>{}{}{}{}<diagonal/></border>",
            bare("left"),
            bare("right"),
            side("top", "medium", green),
            side("bottom", "thin", green)
        ),
    ]
    .concat();
    let formats: String = STYLES
        .iter()
        .enumerate()
        .map(|(i, &(number, align, font, fill, edge))| {
            let wrap = if i == 0 { r#" wrapText="1""# } else { "" };
            format!(
                r#"<xf numFmtId="{number}" fontId="{font}" fillId="{fill}" borderId="{edge}" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1"><alignment horizontal="{align}" vertical="center"{wrap}/></xf>"#
            )
        })
        .collect();
    let base = r#"<sz val="11"/><color rgb="FF000000"/><name val="Calibri"/><family val="2"/>"#;
    let white = r#"<sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/><family val="2"/>"#;
    let fill = |tint: &str| {
        format!(
            r#"<fill><patternFill patternType="solid"><fgColor rgb="{tint}"/><bgColor indexed="64"/></patternFill></fill>"#
        )
    };
    let fills = [
        r#"<fill><patternFill patternType="none"/></fill>"#.to_owned(),
        r#"<fill><patternFill patternType="gray125"/></fill>"#.to_owned(),
        fill(green),
        fill("FFF3F6F4"),
        fill("FFE3EDE7"),
    ]
    .concat();
    format!(
        r#"{HEADER}<styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/></numFmts><fonts count="3"><font>{base}</font><font><b/>{base}</font><font><b/>{white}</font></fonts><fills count="5">{fills}</fills><borders count="4">{borders}</borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="{}">{formats}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
        STYLES.len()
    )
}

fn sheet_xml(sheet: &Sheet, first: bool) -> String {
    let last = sheet.rows.iter().map(Vec::len).max().unwrap_or(1).max(1) - 1;
    let columns: String = sheet
        .widths
        .iter()
        .enumerate()
        .map(|(i, width)| {
            format!(
                r#"<col min="{n}" max="{n}" width="{width}" customWidth="1"/>"#,
                n = i + 1
            )
        })
        .collect();
    let mut data = String::new();
    for (r, row) in sheet.rows.iter().enumerate() {
        let mut cells = String::new();
        for (c, cell) in row.iter().enumerate() {
            let place = format!("{}{}", column(c), r + 1);
            let style = style_of(cell.s, r + 1);
            let head = format!(r#"<c r="{place}" s="{style}""#);
            cells += &match (&cell.f, &cell.v) {
                (Some(f), Value::Number(v)) => {
                    format!("{head}><f>{}</f><v>{v}</v></c>", escape(f))
                }
                (Some(f), Value::Text(v)) => {
                    format!(
                        r#"{head} t="str"><f>{}</f><v>{}</v></c>"#,
                        escape(f),
                        escape(v)
                    )
                }
                (None, Value::Number(v)) => format!("{head}><v>{v}</v></c>"),
                (None, Value::Text(v)) if v.is_empty() => format!("{head}/>"),
                (None, Value::Text(v)) => format!(
                    r#"{head} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    escape(v)
                ),
            };
        }
        let height = if r == 0 && sheet.head_height > 0.0 {
            format!(r#" ht="{}" customHeight="1""#, sheet.head_height)
        } else {
            String::new()
        };
        data += &format!(r#"<row r="{}"{height}>{cells}</row>"#, r + 1);
    }
    let pane = if sheet.freeze_columns > 0 {
        format!(
            r#"<pane xSplit="{}" ySplit="1" topLeftCell="{}2" activePane="bottomRight" state="frozen"/>"#,
            sheet.freeze_columns,
            column(sheet.freeze_columns)
        )
    } else {
        r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#.to_owned()
    };
    let selected = if first { r#" tabSelected="1""# } else { "" };
    let filter = if sheet.filter.is_empty() {
        String::new()
    } else {
        format!(r#"<autoFilter ref="{}"/>"#, sheet.filter)
    };
    format!(
        r#"{HEADER}<worksheet xmlns="{MAIN}"><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><dimension ref="A1:{}{}"/><sheetViews><sheetView showGridLines="0" workbookViewId="0"{selected}>{pane}</sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols>{columns}</cols><sheetData>{data}</sheetData>{filter}<pageMargins left="0.5" right="0.5" top="0.6" bottom="0.6" header="0.3" footer="0.3"/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></worksheet>"#,
        column(last),
        sheet.rows.len().max(1)
    )
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut crc, &byte| {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
        crc
    })
}

/// ZIP tanpa kompresi.
fn zip(files: &[(String, String)]) -> Vec<u8> {
    // 1 Januari 1980: waktu berkas di dalam ZIP tidak dipakai Excel.
    const DATE: u16 = (1 << 5) | 1;
    let (mut body, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let offset = body.len() as u32;
        // versi, bendera (UTF-8), metode, jam, tanggal
        let mut common = Vec::new();
        for value in [20u16, 0x0800, 0, 0, DATE] {
            common.extend(value.to_le_bytes());
        }
        let size = data.len() as u32;
        for value in [crc32(data.as_bytes()), size, size] {
            common.extend(value.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());

        body.extend(0x0403_4b50u32.to_le_bytes());
        body.extend(&common);
        body.extend(name.as_bytes());
        body.extend(data.as_bytes());

        directory.extend(0x0201_4b50u32.to_le_bytes());
        directory.extend(20u16.to_le_bytes());
        directory.extend(&common);
        // komentar, disk, atribut dalam, atribut luar
        directory.extend([0u8; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (start, length, count) = (
        body.len() as u32,
        directory.len() as u32,
        files.len() as u16,
    );
    body.extend(directory);
    body.extend(0x0605_4b50u32.to_le_bytes());
    body.extend([0u8; 4]);
    body.extend(count.to_le_bytes());
    body.extend(count.to_le_bytes());
    body.extend(length.to_le_bytes());
    body.extend(start.to_le_bytes());
    body.extend(0u16.to_le_bytes());
    body
}

pub fn build(sheets: &[Sheet]) -> Vec<u8> {
    let numbered = || (1..=sheets.len()).zip(sheets);
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let overrides: String = numbered()
        .map(|(i, _)| {
            format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="{kind}.worksheet+xml"/>"#)
        })
        .collect();
    let types = format!(
        r#"{HEADER}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.sheet.main+xml"/>{overrides}<Override PartName="/xl/styles.xml" ContentType="{kind}.styles+xml"/></Types>"#
    );
    let root = format!(
        r#"{HEADER}<Relationships xmlns="{PACKAGE}"><Relationship Id="rId1" Type="{RELATIONS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let list: String = numbered()
        .map(|(i, s)| {
            format!(
                r#"<sheet name="{}" sheetId="{i}" r:id="rId{i}"/>"#,
                escape(&s.name)
            )
        })
        .collect();
    let titles: String = sheets
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                r#"<definedName name="_xlnm.Print_Titles" localSheetId="{i}">'{}'!$1:$1</definedName>"#,
                escape(&s.name.replace('\'', "''"))
            )
        })
        .collect();
    let workbook = format!(
        r#"{HEADER}<workbook xmlns="{MAIN}" xmlns:r="{RELATIONS}"><bookViews><workbookView/></bookViews><sheets>{list}</sheets><definedNames>{titles}</definedNames><calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>"#
    );
    let links: String = numbered()
        .map(|(i, _)| {
            format!(r#"<Relationship Id="rId{i}" Type="{RELATIONS}/worksheet" Target="worksheets/sheet{i}.xml"/>"#)
        })
        .collect();
    let book_links = format!(
        r#"{HEADER}<Relationships xmlns="{PACKAGE}">{links}<Relationship Id="rId{}" Type="{RELATIONS}/styles" Target="styles.xml"/></Relationships>"#,
        sheets.len() + 1
    );
    let mut files = vec![
        ("[Content_Types].xml".to_owned(), types),
        ("_rels/.rels".to_owned(), root),
        ("xl/workbook.xml".to_owned(), workbook),
        ("xl/_rels/workbook.xml.rels".to_owned(), book_links),
        ("xl/styles.xml".to_owned(), styles_xml()),
    ];
    for (i, sheet) in numbered() {
        files.push((
            format!("xl/worksheets/sheet{i}.xml"),
            sheet_xml(sheet, i == 1),
        ));
    }
    zip(&files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_crc_and_escape() {
        assert_eq!(
            (column(0), column(25), column(26), column(701), column(702)),
            (
                "A".into(),
                "Z".into(),
                "AA".into(),
                "ZZ".into(),
                "AAA".into()
            )
        );
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(escape("a<b>&\"\u{1}"), "a&lt;b&gt;&amp;&quot;");
    }
}
