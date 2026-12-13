//! The .docx package: a copy of the Word template with the document's own body, footnotes, hyperlinks and lists.
//!
//! Every part of the template (styles, numbering, theme, fonts, headers, footers, settings, pictures) is carried over
//! as it is, so the document looks as the template does; only these change:
//! - word/document.xml: the template's root element and section properties around the document's body. The template's
//!   sample text is not kept.
//! - word/_rels/document.xml.rels: the document's web links added.
//! - word/numbering.xml, word/footnotes.xml: the document's lists and footnotes added (each made if missing).
//! - word/settings.xml: any request to update fields on opening removed (the contents are written out in full).
//! - [Content_Types].xml: a template (.dotx) becomes a document.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};

use super::xml::{esc, Writer};

pub struct Template {
    /// The parts, by name, in the template's order.
    parts: Vec<(String, Vec<u8>)>,
    /// `<w:document ...>`: the namespaces the template declares.
    root: String,
    /// The template's section properties (`<w:sectPr>...</w:sectPr>`), in order; the last is the document's end.
    pub sects: Vec<String>,
    /// The style ids the template defines.
    pub styles: HashSet<String>,
    /// The width of the main body's text (twips), which pictures and equations must fit, and the text's size
    /// (half-points), which gives an em.
    pub text_width: u32,
    pub font_size: u32,
    /// Free ids for the lists the document adds.
    pub next_abstract: u32,
    pub next_num: u32,
}

const DOC: &str = "word/document.xml";
const RELS: &str = "word/_rels/document.xml.rels";
const NUMBERING: &str = "word/numbering.xml";
const FOOTNOTES: &str = "word/footnotes.xml";
const SETTINGS: &str = "word/settings.xml";
const TYPES: &str = "[Content_Types].xml";
const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The value of `attr="..."` in an element's text.
fn attr<'s>(el: &'s str, attr: &str) -> Option<&'s str> {
    let at = el.find(&format!("{attr}=\""))? + attr.len() + 2;
    el[at..].split('"').next()
}

/// Every `<tag ...>...</tag>` (or `<tag .../>`) in `xml`, in order. The template's XML is Word's: elements of one
/// name are not nested in themselves (a section's properties, a paragraph's), which this relies on.
fn elements<'s>(xml: &'s str, tag: &str) -> Vec<&'s str> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut k = 0;
    while let Some(p) = xml[k..].find(&open) {
        let at = k + p;
        let after = xml.as_bytes().get(at + open.len()).copied();
        if !matches!(after, Some(b' ') | Some(b'>') | Some(b'/')) {
            k = at + open.len();
            continue;
        }
        let Some(gt) = xml[at..].find('>') else { break };
        if xml.as_bytes()[at + gt - 1] == b'/' {
            out.push(&xml[at..at + gt + 1]);
            k = at + gt + 1;
            continue;
        }
        let Some(end) = xml[at..].find(&close) else { break };
        out.push(&xml[at..at + end + close.len()]);
        k = at + end + close.len();
    }
    out
}

fn text(parts: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    parts.iter().find(|p| p.0 == name).map(|p| String::from_utf8_lossy(&p.1).into_owned())
}

/// The module's own template, for a document without one: A4 with 2.54 cm margins, a page number at the foot, and
/// the styles the document uses (Calibri, headings bold), so that Word, LibreOffice and others open it alike.
const BUILTIN: [(&str, &str); 10] = [
    (
        TYPES,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#,
    ),
    (
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#,
    ),
    (
        RELS,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/></Relationships>"#,
    ),
    (
        DOC,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body><w:sectPr><w:footerReference w:type="default" r:id="rId5"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="709" w:footer="709" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
    ),
    (
        "word/styles.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="480" w:after="160"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="24"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:sz w:val="48"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:i/><w:sz w:val="18"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="TOCHeading"><w:name w:val="TOC Heading"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="TableofFigures"><w:name w:val="table of figures"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:spacing w:after="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Bibliography"><w:name w:val="Bibliography"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720" w:right="720"/></w:pPr><w:rPr><w:i/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="FootnoteText"><w:name w:val="footnote text"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="0"/></w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Footer"><w:name w:val="footer"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="0"/><w:jc w:val="center"/></w:pPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:u w:val="single"/></w:rPr></w:style></w:styles>"#,
    ),
    (
        SETTINGS,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="720"/><w:characterSpacingControl w:val="doNotCompress"/><w:footnotePr><w:footnote w:id="-1"/><w:footnote w:id="0"/></w:footnotePr><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>"#,
    ),
    (
        NUMBERING,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"></w:numbering>"#,
    ),
    (
        FOOTNOTES,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote></w:footnotes>"#,
    ),
    (
        "word/footer1.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:ftr>"#,
    ),
    (
        "docProps/core.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"></cp:coreProperties>"#,
    ),
];

impl Template {
    /// The module's own template (BUILTIN).
    pub fn builtin() -> Template {
        let mut parts: Vec<(String, Vec<u8>)> = BUILTIN.iter().map(|(n, x)| (n.to_string(), x.as_bytes().to_vec())).collect();
        parts.push(("docProps/app.xml".into(), b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>LaTeX (Obsidian plugin)</Application></Properties>".to_vec()));
        Template::from_parts(parts).expect("the built-in template reads")
    }

    pub fn read(bytes: &[u8]) -> Result<Template, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("the Word template is not a .docx or .dotx file ({e})"))?;
        let mut parts = Vec::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| format!("the Word template could not be read ({e})"))?;
            if f.is_dir() {
                continue;
            }
            let name = f.name().map_err(|e| format!("the Word template has a part without a readable name ({e})"))?.to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(|e| format!("the Word template could not be read: {name} ({e})"))?;
            parts.push((name, data));
        }
        Template::from_parts(parts)
    }

    fn from_parts(parts: Vec<(String, Vec<u8>)>) -> Result<Template, String> {
        let doc = text(&parts, DOC).ok_or("the Word template has no word/document.xml: it is not a Word document")?;
        let root = doc.find("<w:document").and_then(|s| doc[s..].find('>').map(|e| doc[s..s + e + 1].to_string())).ok_or("the Word template's document.xml has no w:document element")?;
        let sects: Vec<String> = elements(&doc, "w:sectPr").into_iter().map(String::from).collect();
        let styles_xml = text(&parts, "word/styles.xml").unwrap_or_default();
        let styles: HashSet<String> = elements(&styles_xml, "w:style").iter().filter_map(|s| attr(s, "w:styleId")).map(String::from).collect();

        // the text's width in the body's section (the last), and the text's size (the document defaults')
        let num = |el: Option<&&str>, a: &str| el.and_then(|e| attr(e, a)).and_then(|v| v.parse::<u32>().ok());
        let body = sects.last().map(String::as_str).unwrap_or("");
        let page = num(elements(body, "w:pgSz").first(), "w:w").unwrap_or(11906);
        let margins = elements(body, "w:pgMar");
        let side = num(margins.first(), "w:left").unwrap_or(1440) + num(margins.first(), "w:right").unwrap_or(1440);
        let text_width = page.saturating_sub(side).max(2000);
        let defaults = elements(&styles_xml, "w:docDefaults");
        let font_size = defaults.first().and_then(|d| num(elements(d, "w:sz").first(), "w:val")).unwrap_or(22);

        let numbering = text(&parts, NUMBERING).unwrap_or_default();
        let max = |tag: &str, a: &str| elements(&numbering, tag).iter().filter_map(|e| attr(e, a)?.parse::<u32>().ok()).max();
        let next_abstract = max("w:abstractNum", "w:abstractNumId").map_or(0, |m| m + 1);
        let next_num = max("w:num", "w:numId").map_or(1, |m| m + 1);
        Ok(Template { parts, root, sects, styles, text_width, font_size, next_abstract, next_num })
    }

    /// The .docx: the template's parts with the document's.
    pub fn write(&self, w: &Writer) -> Result<Vec<u8>, String> {
        let mut parts = self.parts.clone();
        let set = |parts: &mut Vec<(String, Vec<u8>)>, name: &str, data: String| match parts.iter_mut().find(|p| p.0 == name) {
            Some(p) => p.1 = data.into_bytes(),
            None => parts.push((name.to_string(), data.into_bytes())),
        };
        let mut types = text(&parts, TYPES).unwrap_or_default();
        let mut rels = text(&parts, RELS).unwrap_or_else(|| "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".into());
        let mut new_rels = String::new();

        // the body, ended by the template's last section properties
        let end = self.sects.last().cloned().unwrap_or_else(|| "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"709\" w:footer=\"709\" w:gutter=\"0\"/></w:sectPr>".into());
        let document = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}<w:body>{}{end}</w:body></w:document>", self.root, w.body);
        set(&mut parts, DOC, document);

        // lists
        if !w.nums.is_empty() {
            let numbering = text(&parts, NUMBERING).unwrap_or_else(|| {
                new_rels.push_str("<Relationship Id=\"rIdDocxNumbering\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>");
                types = types.replace("</Types>", "<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/></Types>");
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{W_NS}\"></w:numbering>")
            });
            let nums: String = w
                .nums
                .iter()
                .map(|(num, a, restart)| match restart {
                    Some(l) => format!("<w:num w:numId=\"{num}\"><w:abstractNumId w:val=\"{a}\"/><w:lvlOverride w:ilvl=\"{l}\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num>"),
                    None => format!("<w:num w:numId=\"{num}\"><w:abstractNumId w:val=\"{a}\"/></w:num>"),
                })
                .collect();
            // abstract definitions before the first w:num, numbers after the last (the schema's order)
            let abstracts = w.abstracts.concat();
            let numbering = match numbering.find("<w:num ") {
                Some(p) => format!("{}{abstracts}{}", &numbering[..p], &numbering[p..]),
                None => numbering.replace("</w:numbering>", &format!("{abstracts}</w:numbering>")),
            };
            let numbering = match numbering.find("<w:numIdMacAtCleanup") {
                Some(p) => format!("{}{nums}{}", &numbering[..p], &numbering[p..]),
                None => numbering.replace("</w:numbering>", &format!("{nums}</w:numbering>")),
            };
            set(&mut parts, NUMBERING, numbering);
        }

        // footnotes
        if !w.footnotes.is_empty() {
            let notes = text(&parts, FOOTNOTES).unwrap_or_else(|| {
                new_rels.push_str("<Relationship Id=\"rIdDocxFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>");
                types = types.replace("</Types>", "<Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/></Types>");
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"{W_NS}\" xmlns:r=\"{R_NS}\">\
                     <w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
                     <w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote></w:footnotes>"
                )
            });
            // the template's own footnotes (its sample text's) are dropped with that text; its separators stay
            let kept: String = elements(&notes, "w:footnote").into_iter().filter(|f| f.contains("w:type=\"separator\"") || f.contains("w:type=\"continuationSeparator\"")).collect();
            let start = notes.find("<w:footnote ").unwrap_or_else(|| notes.find("</w:footnotes>").unwrap_or(notes.len()));
            let notes = format!("{}{kept}{}</w:footnotes>", &notes[..start], w.footnotes.concat());
            set(&mut parts, FOOTNOTES, notes);
        }

        // web links and pictures
        for (id, url) in &w.links {
            new_rels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>", esc(url)));
        }
        for (name, id, png) in &w.media {
            new_rels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>"));
            parts.push((format!("word/media/{name}"), png.clone()));
        }
        if !w.media.is_empty() && !types.contains("Extension=\"png\"") {
            types = types.replace("<Default ", "<Default Extension=\"png\" ContentType=\"image/png\"/><Default ");
        }
        // the brief's layout over the template's (author, 2026-12-13): text left-aligned, no coloured text
        if let Some(styles) = text(&parts, "word/styles.xml") {
            set(&mut parts, "word/styles.xml", house_style(&styles));
        }
        rels = rels.replace("</Relationships>", &format!("{new_rels}</Relationships>"));
        set(&mut parts, RELS, rels);

        // settings: Word is not asked to update fields on opening (the contents and lists are written out in full, and
        // the prompt would confuse a reader); a template that asks is overruled
        if let Some(settings) = text(&parts, SETTINGS) {
            if let Some(p) = settings.find("<w:updateFields") {
                if let Some(e) = settings[p..].find("/>") {
                    let settings = format!("{}{}", &settings[..p], &settings[p + e + 2..]);
                    set(&mut parts, SETTINGS, settings);
                }
            }
        }

        // a template (.dotx) written as a document
        types = types.replace("wordprocessingml.template.main+xml", "wordprocessingml.document.main+xml");
        set(&mut parts, TYPES, types);

        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        // [Content_Types].xml first, as Word writes it
        parts.sort_by_key(|p| p.0 != TYPES);
        for (name, data) in &parts {
            out.start_file(name.as_str(), opts).map_err(|e| format!("could not write {name} into the .docx ({e})"))?;
            out.write_all(data).map_err(|e| format!("could not write {name} into the .docx ({e})"))?;
        }
        let cursor = out.finish().map_err(|e| format!("could not finish the .docx ({e})"))?;
        Ok(cursor.into_inner())
    }
}

/// The template's styles with the assignment brief's layout over them (author, 2026-12-13; to become settings): text
/// aligned left rather than justified, no coloured text (every style's colour removed, so text, links and captions
/// print in the default black), and lines spaced 1.5 unless the template sets a spacing of its own.
fn house_style(styles: &str) -> String {
    let mut s = styles.replace("<w:jc w:val=\"both\"/>", "<w:jc w:val=\"left\"/>").replace("<w:jc w:val=\"distribute\"/>", "<w:jc w:val=\"left\"/>");
    while let Some(p) = s.find("<w:color ") {
        let Some(e) = s[p..].find("/>") else { break };
        s.replace_range(p..p + e + 2, "");
    }
    if let (Some(a), Some(b)) = (s.find("<w:pPrDefault>"), s.find("</w:pPrDefault>")) {
        let block = &s[a..b];
        let new = match block.find("<w:spacing ") {
            Some(sp) if !block[sp..].split("/>").next().unwrap_or("").contains("w:line=") => {
                format!("{}<w:spacing w:line=\"360\" w:lineRule=\"auto\" {}", &block[..sp], &block[sp + "<w:spacing ".len()..])
            }
            Some(_) => block.to_string(),
            None if block.contains("<w:pPr>") => block.replacen("<w:pPr>", "<w:pPr><w:spacing w:line=\"360\" w:lineRule=\"auto\"/>", 1),
            None => format!("{block}<w:pPr><w:spacing w:line=\"360\" w:lineRule=\"auto\"/></w:pPr>"),
        };
        s = format!("{}{new}{}", &s[..a], &s[b..]);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_briefs_layout_over_the_template() {
        let st = "<w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:after=\"240\"/><w:jc w:val=\"both\"/></w:pPr></w:pPrDefault></w:docDefaults>\
                  <w:style w:styleId=\"Caption\"><w:rPr><w:i/><w:color w:val=\"44546A\" w:themeColor=\"text2\"/></w:rPr></w:style>";
        assert_eq!(
            house_style(st),
            "<w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:line=\"360\" w:lineRule=\"auto\" w:after=\"240\"/><w:jc w:val=\"left\"/></w:pPr></w:pPrDefault></w:docDefaults>\
             <w:style w:styleId=\"Caption\"><w:rPr><w:i/></w:rPr></w:style>"
        );
        let doubled = "<w:pPrDefault><w:pPr><w:spacing w:line=\"480\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault>";
        assert_eq!(house_style(doubled), doubled, "a template's own spacing stays");
    }

    #[test]
    fn elements_and_attributes() {
        let x = "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:numPr><w:numId w:val=\"3\"/></w:numPr></w:pPr></w:p><w:pPr/><w:sectPr w:rsidR=\"1\"><w:pgSz/></w:sectPr><w:sectPrChange/>";
        assert_eq!(elements(x, "w:p").len(), 1);
        assert_eq!(elements(x, "w:sectPr"), ["<w:sectPr w:rsidR=\"1\"><w:pgSz/></w:sectPr>"]);
        assert_eq!(attr(elements(x, "w:numId")[0], "w:val"), Some("3"));
    }
}
