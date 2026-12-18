//! Office 格式导出：Word（.docx）、Excel（.xlsx）、PowerPoint（.pptx）。
//!
//! 写法为本软件自定、未经原版确认：只导出普通子主题的标题和纯文本备注，
//! 其他类别（自由主题、概要、标注等）不导出，数量记在 [`TextExport`]。
//! 这三种格式都是 OOXML 的 zip 包，用 zip 库装最小可用的一套部件。

use crate::tree::{Event, TextExport, walk};
use mm_model::{Document, TopicKey};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn zip_package(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in files {
        out.start_file(name.as_str(), options)
            .map_err(|e| e.to_string())?;
        out.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
}

fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 不允许的字符直接丢掉。
            c if c < ' ' && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn flat(title: &str) -> String {
    title.replace(['\r', '\n'], " ")
}

fn file(name: &str, text: String) -> (String, Vec<u8>) {
    (name.to_string(), text.into_bytes())
}

// ---- Word (.docx) ----

/// 导出 Word：每个普通子主题一段，按深度缩进；中心主题加粗、字号大。
/// 备注的纯文本另起一段。
pub fn docx(doc: &Document, root: TopicKey) -> Result<(Vec<u8>, TextExport), String> {
    let mut stats = TextExport::default();
    let mut body = String::new();
    walk(doc, root, &mut stats, |event| {
        let Event::Enter(topic, depth, note) = event else {
            return;
        };
        let indent = 360u32.saturating_mul(depth.min(40) as u32);
        let text = xml_text(&flat(topic.title_str()));
        let rpr = if depth == 0 {
            "<w:rPr><w:b/><w:sz w:val=\"32\"/></w:rPr>"
        } else {
            ""
        };
        body.push_str(&format!(
            "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr><w:r>{rpr}<w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>"
        ));
        if let Some(note) = note {
            let text = xml_text(&flat(note));
            body.push_str(&format!(
                "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>"
            ));
        }
    });
    let document = format!(
        "{XML_HEAD}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>"
    );
    let content_types = format!(
        "{XML_HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>"
    );
    let rels = format!(
        "{XML_HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>"
    );
    let bytes = zip_package(&[
        file("[Content_Types].xml", content_types),
        file("_rels/.rels", rels),
        file("word/document.xml", document),
    ])?;
    Ok((bytes, stats))
}

// ---- Excel (.xlsx) ----

/// 导出 Excel：一行一个普通子主题，A 列深度（中心主题为 0），B 列标题，C 列纯文本备注。
pub fn xlsx(doc: &Document, root: TopicKey) -> Result<(Vec<u8>, TextExport), String> {
    let mut stats = TextExport::default();
    let mut rows = String::new();
    let mut row_number = 0usize;
    walk(doc, root, &mut stats, |event| {
        let Event::Enter(topic, depth, note) = event else {
            return;
        };
        row_number += 1;
        let n = row_number;
        let title = xml_text(&flat(topic.title_str()));
        rows.push_str(&format!(
            "<row r=\"{n}\"><c r=\"A{n}\"><v>{depth}</v></c><c r=\"B{n}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{title}</t></is></c>"
        ));
        if let Some(note) = note {
            let note = xml_text(&flat(note));
            rows.push_str(&format!(
                "<c r=\"C{n}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{note}</t></is></c>"
            ));
        }
        rows.push_str("</row>");
    });
    let worksheet = format!(
        "{XML_HEAD}<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{rows}</sheetData></worksheet>"
    );
    let workbook = format!(
        "{XML_HEAD}<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"导图\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
    );
    let workbook_rels = format!(
        "{XML_HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>"
    );
    let content_types = format!(
        "{XML_HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>"
    );
    let rels = format!(
        "{XML_HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
    );
    let bytes = zip_package(&[
        file("[Content_Types].xml", content_types),
        file("_rels/.rels", rels),
        file("xl/workbook.xml", workbook),
        file("xl/_rels/workbook.xml.rels", workbook_rels),
        file("xl/worksheets/sheet1.xml", worksheet),
    ])?;
    Ok((bytes, stats))
}
