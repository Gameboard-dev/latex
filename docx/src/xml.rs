//! The document model written as WordprocessingML (the body of word/document.xml, the footnotes, the hyperlinks and
//! list numbering it needs). Styles are the template's, by their standard ids (Heading1, Caption, TOCHeading,
//! Bibliography, Quote, ListParagraph, TableGrid); a style the template lacks is left out and Word uses Normal.

use std::collections::HashMap;

use super::cite::{self, Bibliography};
use super::math;
use super::package::Template;
use super::read::{Block, Inline, Picture, TermDef, TermForm};
use super::Image;

/// Run formatting carried down through nested inlines.
#[derive(Clone, Copy, Default)]
struct Fmt {
    bold: bool,
    italic: bool,
    mono: bool,
    sup: bool,
    /// Font size in half-points; 0 keeps the style's.
    size: u32,
}

pub struct Writer<'a> {
    t: &'a Template,
    labels: &'a HashMap<String, String>,
    bib: &'a Bibliography,
    pictures: &'a dyn Fn(&Picture) -> Option<Image>,
    /// The glossary's entries (read::terms), the keys the text uses, and whether the document prints the list
    /// (`\printterms`), so that an entry in the text links to it.
    terms: &'a [TermDef],
    used_terms: Vec<String>,
    term_list: bool,
    total: usize,
    /// Pictures to add as parts: (part name in word/media, relationship id, PNG bytes).
    pub media: Vec<(String, String, Vec<u8>)>,
    /// Drawing ids (wp:docPr), unique in the document.
    drawing_id: u32,
    /// The list that numbers the headings ("1", "1.1", "1.1.1", as LaTeX prints them).
    heading_num: Option<u32>,
    pub body: String,
    /// `<w:footnote>` elements, ids from 1.
    pub footnotes: Vec<String>,
    /// External hyperlinks: (relationship id, URL).
    pub links: Vec<(String, String)>,
    /// The list definitions this document adds: (abstractNumId, its XML) and (numId, abstractNumId, restart level).
    pub abstracts: Vec<String>,
    pub nums: Vec<(u32, u32, Option<u8>)>,
    bullet: Option<(u32, u32)>,
    ordered_abstract: Option<u32>,
    /// The numId of the open ordered list at each depth.
    ordered: Vec<u32>,
    next_num: u32,
    /// Label -> bookmark name, for the labels that have a bookmark; a heading or float without a label is keyed by
    /// its block's place, `#<index>`.
    marks: HashMap<String, String>,
    /// The contents' entries (level, number, title, bookmark) and the figures' and tables' (kind, number, caption,
    /// bookmark), in the document's order, written into the contents and lists before Word updates them.
    toc: Vec<(u8, String, String, String)>,
    floats: Vec<(&'static str, String, String, String)>,
    mark_id: u32,
    page_break: bool,
    sections_used: usize,
    pub warnings: Vec<String>,
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // characters XML 1.0 does not allow
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// A bookmark name Word accepts for a label (letters, digits and _, at most 40 characters, starting `_Ref` so that
/// Word treats it as hidden, like its own cross-reference bookmarks).
fn mark_name(label: &str, taken: &HashMap<String, String>) -> String {
    let clean: String = label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let mut name: String = format!("_Ref_{clean}").chars().take(40).collect();
    let mut n = 2;
    while taken.values().any(|v| *v == name) {
        let suffix = format!("_{n}");
        name = format!("_Ref_{clean}").chars().take(40 - suffix.len()).collect::<String>() + &suffix;
        n += 1;
    }
    name
}

impl<'a> Writer<'a> {
    pub fn new(
        t: &'a Template,
        labels: &'a HashMap<String, String>,
        bib: &'a Bibliography,
        counts: &'a [(String, usize)],
        pictures: &'a dyn Fn(&Picture) -> Option<Image>,
        terms: &'a [TermDef],
    ) -> Writer<'a> {
        Writer {
            t,
            labels,
            bib,
            pictures,
            terms,
            used_terms: Vec::new(),
            term_list: false,
            total: counts.iter().map(|c| c.1).sum(),
            media: Vec::new(),
            drawing_id: 0,
            heading_num: None,
            body: String::new(),
            footnotes: Vec::new(),
            links: Vec::new(),
            abstracts: Vec::new(),
            nums: Vec::new(),
            bullet: None,
            ordered_abstract: None,
            ordered: Vec::new(),
            next_num: t.next_num,
            marks: HashMap::new(),
            toc: Vec::new(),
            floats: Vec::new(),
            mark_id: 1000,
            page_break: false,
            sections_used: 0,
            warnings: Vec::new(),
        }
    }

    fn style(&self, id: &str) -> String {
        if self.t.styles.contains(id) {
            format!("<w:pStyle w:val=\"{id}\"/>")
        } else {
            String::new()
        }
    }

    pub fn document(&mut self, blocks: &[Block]) {
        // every heading, float and labelled equation gets a bookmark, so that a reference, the contents or a list
        // before it can link to it
        for (i, b) in blocks.iter().enumerate() {
            let label = match b {
                Block::Heading { label, .. } | Block::Figure { label, .. } | Block::Table { label, .. } | Block::Display { label, .. } | Block::Listing { label, .. } => label,
                _ => &None,
            };
            let key = match (label, b) {
                (Some(l), _) => l.clone(),
                (None, Block::Heading { .. } | Block::Figure { .. } | Block::Table { .. } | Block::References | Block::ListOfFigures | Block::ListOfTables) => format!("#{i}"),
                _ => continue,
            };
            let name = mark_name(&key, &self.marks);
            self.marks.insert(key, name);
        }
        self.outline(blocks);
        for (i, b) in blocks.iter().enumerate() {
            self.block(b, i);
        }
    }

    /// Text as one plain string, as an entry of the contents or a list prints it (an entry is one link, which can hold
    /// no other link or equation): citations as the text prints them, references as their numbers, maths as its
    /// characters.
    fn flat(&self, v: &[Inline]) -> String {
        v.iter()
            .map(|i| match i {
                Inline::Text(t) => t.clone(),
                Inline::Math(t) => math::plain(t),
                Inline::Bold(v) | Inline::Italic(v) | Inline::Mono(v) => self.flat(v),
                Inline::Link { text, .. } => self.flat(text),
                Inline::Ref { label, eq } => {
                    let n = self.labels.get(label).cloned().unwrap_or_else(|| "??".into());
                    if *eq {
                        format!("({n})")
                    } else {
                        n
                    }
                }
                Inline::Cite(c) => {
                    let (lead, pieces) = cite::in_text(c, self.bib);
                    lead + &pieces.into_iter().map(|p| p.0).collect::<String>()
                }
                Inline::Note(_) => String::new(),
                Inline::Break => " ".into(),
                Inline::Term { key, form } => match form {
                    TermForm::Text(t) => self.flat(t),
                    _ => self.flat(&self.term_text(key, form)),
                },
            })
            .collect()
    }

    /// What the text prints for a glossary entry: its text, capitalised or plural as the command asks; the key when
    /// the glossary has no such entry.
    fn term_text(&self, key: &str, form: &TermForm) -> Vec<Inline> {
        let Some(t) = self.terms.iter().find(|t| t.key == key) else { return vec![Inline::Text(key.to_string())] };
        let mut v = t.text.clone();
        if matches!(form, TermForm::Capital | TermForm::CapitalPlural) {
            if let Some(Inline::Text(s)) = v.first_mut() {
                let mut c = s.chars();
                if let Some(f) = c.next() {
                    *s = f.to_uppercase().collect::<String>() + c.as_str();
                }
            }
        }
        if matches!(form, TermForm::Plural | TermForm::CapitalPlural) {
            v.push(Inline::Text("s".into()));
        }
        v
    }

    /// The glossary's list where the document prints it (`\printterms`): the entries the text uses, in the order of
    /// their keys as the PDF's list sorts them, each its name (with its long form) in bold and its description below,
    /// as glossaries' altlist style sets them. No page numbers (Word's own layout).
    fn term_list(&mut self) {
        let mut entries: Vec<&TermDef> = self.terms.iter().filter(|t| self.used_terms.contains(&t.key)).collect();
        // makeglossaries sorts the keys without regard to case (precision before PTQ)
        entries.sort_by_key(|t| t.key.to_lowercase());
        let entries: Vec<TermDef> = entries.into_iter().cloned().collect();
        for t in entries {
            let mut name = self.inlines(&t.name, Fmt { bold: true, ..Fmt::default() });
            if !t.long.is_empty() {
                name.push_str(&self.run(" (", Fmt { bold: true, ..Fmt::default() }));
                name.push_str(&self.inlines(&t.long, Fmt { bold: true, ..Fmt::default() }));
                name.push_str(&self.run(")", Fmt { bold: true, ..Fmt::default() }));
            }
            self.mark_id += 1;
            let id = self.mark_id;
            let mark = term_mark(&t.key);
            self.body.push_str(&format!(
                "<w:p><w:pPr><w:keepNext/><w:spacing w:after=\"0\"/></w:pPr><w:bookmarkStart w:id=\"{id}\" w:name=\"{mark}\"/>{name}<w:bookmarkEnd w:id=\"{id}\"/></w:p>"
            ));
            let desc = self.inlines(&t.description, Fmt::default());
            self.body.push_str(&format!("<w:p><w:pPr><w:ind w:left=\"567\"/></w:pPr>{desc}</w:p>"));
        }
    }

    /// The key of block `i`'s bookmark: its label, or its place.
    fn key(label: Option<&String>, i: usize) -> String {
        label.cloned().unwrap_or_else(|| format!("#{i}"))
    }

    /// The entries of the contents and of the lists of figures and tables, gathered before the document is written,
    /// since the contents come first. Numbers are LaTeX's (main.aux), or counted for a heading without a label.
    fn outline(&mut self, blocks: &[Block]) {
        // the glossary entries the text uses, which the list prints (as glossaries prints only those)
        fn walk(v: &[Inline], out: &mut Vec<String>) {
            for i in v {
                match i {
                    Inline::Term { key, form } => {
                        if !out.contains(key) {
                            out.push(key.clone());
                        }
                        if let TermForm::Text(t) = form {
                            walk(t, out);
                        }
                    }
                    Inline::Bold(v) | Inline::Italic(v) | Inline::Mono(v) | Inline::Note(v) => walk(v, out),
                    Inline::Link { text, .. } => walk(text, out),
                    _ => {}
                }
            }
        }
        for b in blocks {
            match b {
                Block::Heading { text, .. } | Block::Para(text) | Block::Quote(text) => walk(text, &mut self.used_terms),
                Block::Item { label, text, .. } => {
                    walk(label.as_deref().unwrap_or(&[]), &mut self.used_terms);
                    walk(text, &mut self.used_terms);
                }
                Block::Figure { caption, .. } | Block::Listing { caption, .. } => walk(caption, &mut self.used_terms),
                Block::Table { caption, rows, .. } => {
                    walk(caption, &mut self.used_terms);
                    rows.iter().flatten().for_each(|c| walk(c, &mut self.used_terms));
                }
                Block::Terms => self.term_list = true,
                _ => {}
            }
        }
        let mut h = [0usize; 3];
        for (i, b) in blocks.iter().enumerate() {
            let mark = |k: String, marks: &HashMap<String, String>| marks.get(&k).cloned().unwrap_or_default();
            match b {
                Block::Heading { level, numbered, appendix, label, text } if *level <= 3 => {
                    let l = *level as usize;
                    let counted = if *numbered && !*appendix {
                        h[l - 1] += 1;
                        h[l..].iter_mut().for_each(|x| *x = 0);
                        h[..l].iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".")
                    } else {
                        String::new()
                    };
                    let n = if *numbered { label.as_ref().and_then(|x| self.labels.get(x)).cloned().unwrap_or(counted) } else { String::new() };
                    self.toc.push((*level, n, self.flat(text), mark(Self::key(label.as_ref(), i), &self.marks)));
                }
                Block::References => self.toc.push((1, String::new(), "References".into(), mark(format!("#{i}"), &self.marks))),
                Block::ListOfFigures => self.toc.push((1, String::new(), "List of Figures".into(), mark(format!("#{i}"), &self.marks))),
                Block::ListOfTables => self.toc.push((1, String::new(), "List of Tables".into(), mark(format!("#{i}"), &self.marks))),
                Block::Figure { label, caption, .. } | Block::Table { label, caption, .. } => {
                    let kind = if matches!(b, Block::Figure { .. }) { "Figure" } else { "Table" };
                    let n = label.as_ref().and_then(|x| self.labels.get(x)).cloned().unwrap_or_else(|| "?".into());
                    self.floats.push((kind, n, self.flat(caption), mark(Self::key(label.as_ref(), i), &self.marks)));
                }
                _ => {}
            }
        }
    }

    /// A field (the contents, a list of figures) written out in full: its result is the entries, built here from
    /// LaTeX's numbers and captions, so the document opens with them complete and asks nothing (author, 2026-12-13:
    /// "generated BEFORE the word document is output"; an examiner must not meet an empty list or an update prompt).
    /// The entries carry no page numbers: pages are Word's own layout, which only Word can count, so any number
    /// written here could be wrong. Each entry links to its heading or caption, and Update Field in Word (or printing
    /// with "update fields") adds Word's page numbers.
    fn field_with_entries(&mut self, instr: &str, entries: Vec<(String, String, String)>, placeholder: &str) {
        // (paragraph properties, the entry's runs, bookmark) per entry
        let begin = format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
            esc(instr)
        );
        if entries.is_empty() {
            self.body.push_str(&format!("<w:p>{begin}<w:r><w:t>{}</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>", esc(placeholder)));
            return;
        }
        let n = entries.len();
        for (k, (ppr, inner, mark)) in entries.into_iter().enumerate() {
            let start = if k == 0 { begin.as_str() } else { "" };
            let link = if mark.is_empty() { inner } else { format!("<w:hyperlink w:anchor=\"{mark}\" w:history=\"1\">{inner}</w:hyperlink>") };
            let end = if k + 1 == n { "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>" } else { "" };
            self.body.push_str(&format!("<w:p><w:pPr>{ppr}</w:pPr>{start}{link}{end}</w:p>"));
        }
    }

    fn contents(&mut self) {
        let style = self.style("TOCHeading");
        let fallback = if style.is_empty() { "<w:rPr><w:b/></w:rPr>" } else { "" };
        self.body.push_str(&format!("<w:p><w:pPr>{style}</w:pPr><w:r>{fallback}<w:t>Contents</w:t></w:r></w:p>"));
        let toc = self.toc.clone();
        let entries = toc
            .into_iter()
            .map(|(level, n, title, mark)| {
                // laid out here rather than by the template's TOC styles, whose tabs and weights vary by level (Word's
                // Update Field lays the entries out again in those styles)
                let indent = 284 * (level as u32 - 1);
                let ppr = format!(
                    "<w:tabs><w:tab w:val=\"left\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{}\"/></w:tabs><w:spacing w:before=\"{}\" w:after=\"40\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"{indent}\"/>",
                    indent + if level == 1 { 567 } else { 851 },
                    self.t.text_width,
                    if level == 1 { 120 } else { 0 }
                );
                let fmt = Fmt { bold: level == 1, ..Fmt::default() };
                let number = if n.is_empty() { String::new() } else { format!("{}<w:r><w:tab/></w:r>", self.run(&n, fmt)) };
                (ppr, format!("{number}{}", self.run(&title, fmt)), mark)
            })
            .collect();
        self.field_with_entries("TOC \\o \"1-3\" \\h \\z \\u", entries, "Right-click and choose Update Field to show the table of contents.");
    }

    /// A list of figures or tables: a heading the contents lists, as the PDF's, and the list as a field over the
    /// captions' SEQ fields.
    fn list_of(&mut self, title: &str, kind: &str, i: usize) {
        let style = self.style("Heading1");
        let inner = self.bookmark(Some(&format!("#{i}")), format!("<w:r><w:t>{title}</w:t></w:r>"));
        self.body.push_str(&format!("<w:p><w:pPr>{style}<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"0\"/></w:numPr></w:pPr>{inner}</w:p>"));
        let style = if self.t.styles.contains("TableofFigures") { self.style("TableofFigures") } else { self.style("TOC1") };
        let floats = self.floats.clone();
        let entries = floats
            .into_iter()
            .filter(|f| f.0 == kind)
            .map(|(_, n, caption, mark)| {
                let ppr = format!("{style}<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{}\"/></w:tabs><w:spacing w:before=\"0\" w:after=\"60\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:left=\"0\"/>", self.t.text_width);
                (ppr, self.run(&format!("{kind} {n}: {caption}"), Fmt::default()), mark)
            })
            .collect();
        self.field_with_entries(&format!("TOC \\h \\z \\c \"{kind}\""), entries, &format!("No {}s.", kind.to_lowercase()));
    }

    /// A page break waits until something follows it: a section break replaces it (it starts a page itself), and the
    /// end of the document drops it, so neither leaves an empty page.
    fn flush_break(&mut self) {
        if std::mem::take(&mut self.page_break) {
            self.body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
    }

    /// The template's next section break (its page setup, headers and footers), if it has one left before its last.
    fn section_break(&mut self) {
        self.page_break = false;
        if self.sections_used + 1 < self.t.sects.len() {
            let s = &self.t.sects[self.sections_used];
            self.body.push_str(&format!("<w:p><w:pPr>{s}</w:pPr></w:p>"));
            self.sections_used += 1;
        } else {
            self.body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
    }

    fn bookmark(&mut self, label: Option<&String>, inner: String) -> String {
        match label.and_then(|l| self.marks.get(l)) {
            Some(name) => {
                self.mark_id += 1;
                let id = self.mark_id;
                format!("<w:bookmarkStart w:id=\"{id}\" w:name=\"{name}\"/>{inner}<w:bookmarkEnd w:id=\"{id}\"/>")
            }
            None => inner,
        }
    }

    fn number(&mut self, label: Option<&String>, fallback: &str) -> String {
        match label.and_then(|l| self.labels.get(l)) {
            Some(n) => n.clone(),
            None => fallback.to_string(),
        }
    }

    fn block(&mut self, b: &Block, i: usize) {
        if !matches!(b, Block::PageBreak | Block::BodyStarts) {
            self.flush_break();
        }
        match b {
            Block::Heading { level, numbered, appendix, label, text } => self.heading(*level, *numbered, *appendix, &Self::key(label.as_ref(), i), label.as_ref(), text),
            Block::Para(text) => {
                let runs = self.inlines(text, Fmt::default());
                self.body.push_str(&format!("<w:p>{runs}</w:p>"));
            }
            Block::Quote(text) => {
                let (style, runs) = (self.style("Quote"), self.inlines(text, Fmt::default()));
                self.body.push_str(&format!("<w:p><w:pPr>{style}</w:pPr>{runs}</w:p>"));
            }
            Block::Item { ordered, depth, start, label, text } => self.item(*ordered, *depth, *start, label.as_deref(), text),
            // each section's count is the PDF's alone; the Word document's cover has the total (author, 2026-12-13)
            Block::WordCount(_) => {}
            Block::TitlePage(fields) => self.title_page(fields),
            Block::Contents => self.contents(),
            Block::ListOfFigures => self.list_of("List of Figures", "Figure", i),
            Block::ListOfTables => self.list_of("List of Tables", "Table", i),
            Block::References => self.references(i),
            Block::Terms => self.term_list(),
            Block::PageBreak => self.page_break = true,
            Block::BodyStarts => self.section_break(),
            Block::Figure { label, caption, picture } => {
                let n = self.number(label.as_ref(), "?");
                self.figure(picture.as_ref(), &n, caption);
                self.caption("Figure", &n, &Self::key(label.as_ref(), i), caption);
            }
            Block::Table { label, caption, rows, header, align, size, wide } => {
                let n = self.number(label.as_ref(), "?");
                self.caption("Table", &n, &Self::key(label.as_ref(), i), caption);
                self.table(rows, *header, align, size.as_deref(), *wide);
            }
            Block::Listing { label, caption } => {
                let n = self.number(label.as_ref(), "?");
                self.warnings.push(format!("listing {n}: code listings are not yet in the Word document"));
                let note = self.run("[Code listings are not yet in the Word document.]", Fmt { italic: true, ..Fmt::default() });
                self.body.push_str(&format!("<w:p>{note}</w:p>"));
                self.caption("Listing", &n, &Self::key(label.as_ref(), i), caption);
            }
            Block::Display { tex, label } => self.display(tex, label.as_ref()),
        }
    }

    fn heading(&mut self, level: u8, numbered: bool, appendix: bool, key: &String, label: Option<&String>, text: &[Inline]) {
        let runs = self.inlines(text, Fmt::default());
        if level >= 4 {
            // \paragraph: a bold lead-in; the template keeps Heading 4 and 5 for its own purposes
            let runs = self.inlines(text, Fmt { bold: true, ..Fmt::default() });
            let inner = self.bookmark(Some(key), runs);
            self.body.push_str(&format!("<w:p><w:pPr><w:keepNext/></w:pPr>{inner}</w:p>"));
            return;
        }
        // Word numbers the chapters with a list of its own, written as LaTeX numbers them ("1", "1.1"); the appendices
        // are lettered by LaTeX, so their letter is written as text
        let (num, prefix) = match (numbered, appendix) {
            (true, false) => {
                let id = self.heading_list();
                (format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{id}\"/></w:numPr>", level - 1), String::new())
            }
            (true, true) => {
                let n = self.number(label, "");
                ("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"0\"/></w:numPr>".to_string(), if n.is_empty() { n } else { format!("{n}\u{2002}") })
            }
            (false, _) => ("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"0\"/></w:numPr>".to_string(), String::new()),
        };
        let style = self.style(&format!("Heading{level}"));
        let prefix = if prefix.is_empty() { prefix } else { self.run(&prefix, Fmt::default()) };
        let inner = self.bookmark(Some(key), format!("{prefix}{runs}"));
        self.body.push_str(&format!("<w:p><w:pPr>{style}{num}</w:pPr>{inner}</w:p>"));
    }

    fn caption(&mut self, kind: &str, n: &str, key: &String, caption: &[Inline]) {
        let style = self.style("Caption");
        // "Figure 3:" with a SEQ field, so Word's Insert Table of Figures and Cross-reference know it; the field's
        // shown value is LaTeX's number
        let seq = format!(
            "<w:r><w:t xml:space=\"preserve\">{kind} </w:t></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> SEQ {kind} \\* ARABIC </w:instrText></w:r>\
             <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>{}</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:t xml:space=\"preserve\">: </w:t></w:r>",
            esc(n)
        );
        let runs = self.inlines(caption, Fmt::default());
        let inner = self.bookmark(Some(key), seq);
        let keep = if kind == "Table" { "<w:keepNext/>" } else { "" };
        self.body.push_str(&format!("<w:p><w:pPr>{style}{keep}</w:pPr>{inner}{runs}</w:p>"));
    }

    /// A table as booktabs sets it in the PDF: a heavier rule above and below, a light one under the header, no
    /// vertical rules; each column aligned as its specification says, at the table's size; across the line when the
    /// PDF's is (tabularx).
    fn table(&mut self, rows: &[Vec<Vec<Inline>>], header: usize, align: &[char], size: Option<&str>, wide: bool) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        // the PDF's sizes relative to its 11 pt text, applied to the document's text size
        let base = self.t.font_size as f32;
        let factor = match size {
            Some("tiny") => 0.6,
            Some("scriptsize") => 0.75,
            Some("footnotesize") => 0.85,
            Some("small") => 0.9,
            _ => 1.0,
        };
        let pts = ((base * factor) as u32).max(14);
        let width = if wide { "<w:tblW w:w=\"5000\" w:type=\"pct\"/>" } else { "<w:tblW w:w=\"0\" w:type=\"auto\"/>" };
        let rule = |w: u32| format!("w:val=\"single\" w:sz=\"{w}\" w:space=\"0\" w:color=\"auto\"");
        let mut x = format!(
            "<w:tbl><w:tblPr>{width}<w:tblBorders><w:top {}/><w:bottom {}/></w:tblBorders><w:tblLayout w:type=\"autofit\"/>\
             <w:tblCellMar><w:left w:w=\"85\" w:type=\"dxa\"/><w:right w:w=\"85\" w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"0000\"/></w:tblPr><w:tblGrid>",
            rule(8),
            rule(8)
        );
        for _ in 0..cols {
            x.push_str("<w:gridCol/>");
        }
        x.push_str("</w:tblGrid>");
        for (r, row) in rows.iter().enumerate() {
            let head = r < header;
            x.push_str(if head { "<w:tr><w:trPr><w:tblHeader/></w:trPr>" } else { "<w:tr>" });
            for c in 0..cols {
                let runs = row.get(c).map(|cell| self.inlines(cell, Fmt { size: pts, ..Fmt::default() })).unwrap_or_default();
                let jc = match align.get(c) {
                    Some('r') => "right",
                    Some('c') => "center",
                    _ => "left",
                };
                let under = if header > 0 && r + 1 == header { format!("<w:tcBorders><w:bottom {}/></w:tcBorders>", rule(4)) } else { String::new() };
                x.push_str(&format!(
                    "<w:tc><w:tcPr>{under}</w:tcPr><w:p><w:pPr><w:spacing w:before=\"20\" w:after=\"20\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"{jc}\"/></w:pPr>{runs}</w:p></w:tc>"
                ));
            }
            x.push_str("</w:tr>");
        }
        x.push_str("</w:tbl><w:p/>");
        self.body.push_str(&x);
    }

    fn item(&mut self, ordered: bool, depth: u8, start: bool, label: Option<&[Inline]>, text: &[Inline]) {
        let style = self.style("ListParagraph");
        let runs = self.inlines(text, Fmt::default());
        if let Some(label) = label {
            // a labelled item (\item[\textbf{H1}]): the label in place of a number, hanging
            let lab = self.inlines(label, Fmt::default());
            let left = 720 * (depth as u32 + 1) + 360;
            self.body.push_str(&format!(
                "<w:p><w:pPr>{style}<w:tabs><w:tab w:val=\"left\" w:pos=\"{left}\"/></w:tabs><w:ind w:left=\"{left}\" w:hanging=\"{}\"/></w:pPr>{lab}<w:r><w:tab/></w:r>{runs}</w:p>",
                720 + 360
            ));
            return;
        }
        let id = if ordered { self.ordered_num(depth, start) } else { self.bullet_num() };
        self.body.push_str(&format!("<w:p><w:pPr>{style}<w:numPr><w:ilvl w:val=\"{depth}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr>{runs}</w:p>"));
    }

    /// The headings' list, made at the first numbered heading.
    fn heading_list(&mut self) -> u32 {
        if let Some(id) = self.heading_num {
            return id;
        }
        let a = self.t.next_abstract + self.abstracts.len() as u32;
        let lvls: String = ["%1", "%1.%2", "%1.%2.%3"]
            .iter()
            .enumerate()
            .map(|(i, t)| format!("<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:pStyle w:val=\"Heading{}\"/><w:lvlText w:val=\"{t}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"720\"/></w:pPr></w:lvl>", i + 1))
            .collect();
        self.abstracts.push(format!("<w:abstractNum w:abstractNumId=\"{a}\"><w:multiLevelType w:val=\"multilevel\"/>{lvls}</w:abstractNum>"));
        let num = self.next_num;
        self.next_num += 1;
        self.nums.push((num, a, None));
        self.heading_num = Some(num);
        num
    }

    /// A figure's picture, as large as LaTeX drew it and no wider than the text.
    fn figure(&mut self, picture: Option<&Picture>, n: &str, caption: &[Inline]) {
        let image = picture.and_then(|p| (self.pictures)(p));
        let Some(image) = image.filter(|i| png_size(&i.png).is_some()) else {
            self.warnings.push(format!("figure {n}: no picture to put in the Word document"));
            let note = self.run("[The picture could not be made.]", Fmt { italic: true, ..Fmt::default() });
            self.body.push_str(&format!("<w:p><w:pPr><w:keepNext/><w:jc w:val=\"center\"/></w:pPr>{note}</w:p>"));
            return;
        };
        let (w, h) = png_size(&image.png).unwrap();
        let emu = |px: u32| (px as f64 / image.dpi.max(1.0) as f64 * 914_400.0) as u64;
        let (mut cx, mut cy) = (emu(w), emu(h));
        let max = self.t.text_width as u64 * 635; // twips to EMU
        if cx > max {
            cy = cy * max / cx;
            cx = max;
        }
        self.drawing_id += 1;
        let id = self.drawing_id;
        let rel = format!("rIdDocxImg{id}");
        self.media.push((format!("docx_figure{id}.png"), rel.clone(), image.png));
        let descr = esc(&self.flat(caption));
        self.body.push_str(&format!(
            "<w:p><w:pPr><w:keepNext/><w:spacing w:after=\"120\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing>\
             <wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Figure {n}\" descr=\"{descr}\"/>\
             <wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
             <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"figure{id}.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
             <pic:blipFill><a:blip r:embed=\"{rel}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
             </a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
        ));
    }

    /// Displayed maths as a Word equation. A numbered one sits in a borderless table of three columns, the equation
    /// centred and LaTeX's number at the right margin, which Word and other editors all show as it is meant (Word's
    /// own `#(n)` numbering shows "#(1)" in LibreOffice and in Word before 2016). The equation is broken into lines
    /// when wider than its column.
    fn display(&mut self, tex: &str, label: Option<&String>) {
        let em = (self.t.font_size * 10).max(1) as f32; // twips per em: half-points x 10
        let width = self.t.text_width;
        let Some(label) = label else {
            let m = math::display(tex, width as f32 / em, &mut self.warnings);
            self.body.push_str(&format!("<w:p><w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"center\"/></w:pPr>{m}</w:p>"));
            return;
        };
        let side = width / 10;
        let middle = width - 2 * side;
        let m = math::display(tex, middle as f32 / em, &mut self.warnings);
        let n = self.number(Some(label), "?");
        let number = self.bookmark(Some(label), format!("<w:r><w:t>({})</w:t></w:r>", esc(&n)));
        let cell = |w: u32, inner: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/><w:vAlign w:val=\"center\"/></w:tcPr>{inner}</w:tc>");
        let tight = "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/>";
        let none = "<w:top w:val=\"nil\"/><w:left w:val=\"nil\"/><w:bottom w:val=\"nil\"/><w:right w:val=\"nil\"/><w:insideH w:val=\"nil\"/><w:insideV w:val=\"nil\"/>";
        self.body.push_str(&format!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"{width}\" w:type=\"dxa\"/><w:tblBorders>{none}</w:tblBorders><w:tblLayout w:type=\"fixed\"/>\
             <w:tblCellMar><w:left w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"0\" w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"0000\"/></w:tblPr>\
             <w:tblGrid><w:gridCol w:w=\"{side}\"/><w:gridCol w:w=\"{middle}\"/><w:gridCol w:w=\"{side}\"/></w:tblGrid><w:tr>{}{}{}</w:tr></w:tbl>\
             <w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"120\" w:lineRule=\"exact\"/></w:pPr></w:p>",
            cell(side, &format!("<w:p><w:pPr>{tight}</w:pPr></w:p>")),
            cell(middle, &format!("<w:p><w:pPr>{tight}<w:jc w:val=\"center\"/></w:pPr>{m}</w:p>")),
            cell(side, &format!("<w:p><w:pPr>{tight}<w:jc w:val=\"right\"/></w:pPr>{number}</w:p>")),
        ));
    }

    fn bullet_num(&mut self) -> u32 {
        if let Some((_, num)) = self.bullet {
            return num;
        }
        let a = self.t.next_abstract + self.abstracts.len() as u32;
        let marks = ["\u{2022}", "\u{2013}", "\u{2022}", "\u{2013}"];
        let lvls: String = (0..4)
            .map(|i| {
                format!(
                    "<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                    marks[i],
                    720 * (i + 1)
                )
            })
            .collect();
        self.abstracts.push(format!("<w:abstractNum w:abstractNumId=\"{a}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{lvls}</w:abstractNum>"));
        let num = self.next_num;
        self.next_num += 1;
        self.nums.push((num, a, None));
        self.bullet = Some((a, num));
        num
    }

    /// An ordered list's numId: a new one at the list's first item, so that each list counts from 1.
    fn ordered_num(&mut self, depth: u8, start: bool) -> u32 {
        let a = match self.ordered_abstract {
            Some(a) => a,
            None => {
                let a = self.t.next_abstract + self.abstracts.len() as u32;
                let fmts = [("decimal", "%1."), ("lowerLetter", "(%2)"), ("lowerRoman", "%3."), ("decimal", "%4.")];
                let lvls: String = fmts
                    .iter()
                    .enumerate()
                    .map(|(i, (f, t))| {
                        format!(
                            "<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{f}\"/><w:lvlText w:val=\"{t}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                            720 * (i + 1)
                        )
                    })
                    .collect();
                self.abstracts.push(format!("<w:abstractNum w:abstractNumId=\"{a}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{lvls}</w:abstractNum>"));
                self.ordered_abstract = Some(a);
                a
            }
        };
        let d = depth as usize;
        if start || self.ordered.len() <= d {
            let num = self.next_num;
            self.next_num += 1;
            self.nums.push((num, a, Some(depth)));
            self.ordered.truncate(d);
            self.ordered.resize(d + 1, num);
            self.ordered[d] = num;
        }
        self.ordered[d]
    }

    /// The title page, as the example preamble's \maketitlepage lays it out, in the template's Title style.
    fn title_page(&mut self, fields: &[(String, String)]) {
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).filter(|v| !v.trim().is_empty());
        let mut lines: Vec<(String, &str, u32)> = Vec::new(); // (text, style or "", half-points)
        let mut add = |text: Option<String>, style: &'static str, size: u32| {
            if let Some(t) = text {
                lines.push((t, style, size));
            }
        };
        add(get("University"), "", 28);
        add(get("Department"), "", 28);
        add(Some(String::new()), "", 24);
        add(get("Title"), "Title", 0);
        add(get("Subtitle"), "", 32);
        add(Some(String::new()), "", 24);
        add(get("Author"), "", 28);
        add(get("StudentId").map(|v| format!("Student ID: {v}")), "", 28);
        add(Some(String::new()), "", 24);
        add(Some("A dissertation submitted in partial fulfilment of the requirements for the degree of".into()), "", 24);
        add(get("Degree"), "", 28);
        add(Some(String::new()), "", 24);
        add(get("Supervisor").map(|v| format!("Supervisor: {v}")), "", 24);
        add(get("Module").map(|v| format!("Module: {v}")), "", 24);
        if self.total > 0 || get("WordCountNote").is_some() {
            let note = get("WordCountNote").map(|n| format!(" {n}")).unwrap_or_default();
            add(Some(format!("Word count: {}{note}", crate::thousands(self.total))), "", 24);
        }
        add(get("Date"), "", 24);
        for (text, style, size) in lines {
            let st = if style.is_empty() { String::new() } else { self.style(style) };
            let runs = if text.is_empty() {
                String::new()
            } else {
                // a field may hold LaTeX (\&, $x$), as in the PDF
                let inl = super::read::inline_text(&text);
                self.inlines(&inl, Fmt { size, ..Fmt::default() })
            };
            // single-spaced, so the page holds it whatever the body's spacing
            self.body.push_str(&format!("<w:p><w:pPr>{st}<w:spacing w:before=\"0\" w:after=\"160\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"center\"/></w:pPr>{runs}</w:p>"));
        }
        self.section_break();
    }

    fn references(&mut self, i: usize) {
        let style = self.style("Heading1");
        let inner = self.bookmark(Some(&format!("#{i}")), "<w:r><w:t>References</w:t></w:r>".into());
        self.body.push_str(&format!("<w:p><w:pPr>{style}<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"0\"/></w:numPr></w:pPr>{inner}</w:p>"));
        let style = self.style("Bibliography");
        let entries = self.bib.entries.clone();
        for (k, (_, label, runs)) in entries.iter().enumerate() {
            self.mark_id += 1;
            let id = self.mark_id;
            let mut x = format!(
                "<w:p><w:pPr>{style}<w:tabs><w:tab w:val=\"left\" w:pos=\"567\"/></w:tabs><w:ind w:left=\"567\" w:hanging=\"567\"/><w:jc w:val=\"left\"/></w:pPr>\
                 <w:bookmarkStart w:id=\"{id}\" w:name=\"_Bib{}\"/><w:r><w:t>{}</w:t></w:r><w:bookmarkEnd w:id=\"{id}\"/><w:r><w:tab/></w:r>",
                k + 1,
                esc(label)
            );
            for r in runs {
                let f = Fmt { bold: r.bold, italic: r.italic, sup: r.sup, ..Fmt::default() };
                match &r.url {
                    Some(url) => {
                        let id = self.link(url);
                        x.push_str(&format!("<w:hyperlink r:id=\"{id}\" w:history=\"1\">{}</w:hyperlink>", self.run_styled(&r.text, f, "Hyperlink")));
                    }
                    None => x.push_str(&self.run(&r.text, f)),
                }
            }
            x.push_str("</w:p>");
            self.body.push_str(&x);
        }
    }

    fn link(&mut self, url: &str) -> String {
        let id = format!("rIdDocx{}", self.links.len() + 1);
        self.links.push((id.clone(), url.to_string()));
        id
    }

    fn rpr(&self, f: Fmt, style: &str) -> String {
        let mut p = String::new();
        if !style.is_empty() && self.t.styles.contains(style) {
            p.push_str(&format!("<w:rStyle w:val=\"{style}\"/>"));
        }
        if f.mono {
            p.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        }
        if f.bold {
            p.push_str("<w:b/>");
        }
        if f.italic {
            p.push_str("<w:i/>");
        }
        if f.size > 0 {
            p.push_str(&format!("<w:sz w:val=\"{}\"/>", f.size));
        }
        if f.sup {
            p.push_str("<w:vertAlign w:val=\"superscript\"/>");
        }
        if p.is_empty() {
            p
        } else {
            format!("<w:rPr>{p}</w:rPr>")
        }
    }

    fn run(&self, text: &str, f: Fmt) -> String {
        self.run_styled(text, f, "")
    }

    fn run_styled(&self, text: &str, f: Fmt, style: &str) -> String {
        format!("<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>", self.rpr(f, style), esc(text))
    }

    fn inlines(&mut self, v: &[Inline], f: Fmt) -> String {
        let mut x = String::new();
        for i in v {
            match i {
                Inline::Text(t) => x.push_str(&self.run(t, f)),
                Inline::Bold(v) => x.push_str(&self.inlines(v, Fmt { bold: true, ..f })),
                Inline::Italic(v) => x.push_str(&self.inlines(v, Fmt { italic: !f.italic, ..f })),
                Inline::Mono(v) => x.push_str(&self.inlines(v, Fmt { mono: true, ..f })),
                Inline::Math(tex) => x.push_str(&math::inline(tex, &mut self.warnings)),
                Inline::Break => x.push_str("<w:r><w:br/></w:r>"),
                Inline::Link { url, text } => {
                    let id = self.link(url);
                    let mut inner = String::new();
                    for t in text {
                        // a link's text keeps the template's Hyperlink style
                        let s = match t {
                            Inline::Text(s) => s.clone(),
                            other => plain(std::slice::from_ref(other)),
                        };
                        inner.push_str(&self.run_styled(&s, f, "Hyperlink"));
                    }
                    x.push_str(&format!("<w:hyperlink r:id=\"{id}\" w:history=\"1\">{inner}</w:hyperlink>"));
                }
                Inline::Ref { label, eq } => {
                    let n = match self.labels.get(label) {
                        Some(n) => n.clone(),
                        None => {
                            self.warnings.push(format!("\\ref{{{label}}}: no number in main.aux, printed as ??"));
                            "??".into()
                        }
                    };
                    let n = if *eq { format!("({n})") } else { n };
                    let run = self.run(&n, f);
                    // in the text's colour: a reference links to its target without looking like a web link
                    match self.marks.get(label) {
                        Some(m) => x.push_str(&format!("<w:hyperlink w:anchor=\"{m}\" w:history=\"1\">{run}</w:hyperlink>")),
                        None => x.push_str(&run),
                    }
                }
                Inline::Cite(c) => {
                    let (lead, pieces) = cite::in_text(c, self.bib);
                    if !lead.is_empty() {
                        x.push_str(&self.run(&lead, f));
                    }
                    for (text, n) in pieces {
                        let run = self.run(&text, f);
                        match n {
                            // the number links to its entry, in the text's colour (author, 2026-12-13)
                            Some(n) => x.push_str(&format!("<w:hyperlink w:anchor=\"_Bib{n}\" w:history=\"1\">{run}</w:hyperlink>")),
                            None => x.push_str(&run),
                        }
                    }
                }
                Inline::Term { key, form } => {
                    if !self.terms.iter().any(|t| &t.key == key) {
                        self.warnings.push(format!("glossary entry {key}: used in the text but not defined, printed as its key"));
                    }
                    let text = match form {
                        TermForm::Text(t) => t.clone(),
                        _ => self.term_text(key, form),
                    };
                    let runs = self.inlines(&text, f);
                    // linked to its entry in the list, in the text's colour, as the PDF's \gls links
                    if self.term_list && self.terms.iter().any(|t| &t.key == key) {
                        x.push_str(&format!("<w:hyperlink w:anchor=\"{}\" w:history=\"1\">{runs}</w:hyperlink>", term_mark(key)));
                    } else {
                        x.push_str(&runs);
                    }
                }
                Inline::Note(v) => {
                    let id = self.footnotes.len() + 1;
                    let runs = self.inlines(v, Fmt { size: 20, ..Fmt::default() });
                    let style = self.style("FootnoteText");
                    self.footnotes.push(format!(
                        "<w:footnote w:id=\"{id}\"><w:p><w:pPr>{style}<w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/><w:sz w:val=\"20\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:rPr><w:sz w:val=\"20\"/></w:rPr><w:t xml:space=\"preserve\"> </w:t></w:r>{runs}</w:p></w:footnote>"
                    ));
                    x.push_str(&format!("<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteReference w:id=\"{id}\"/></w:r>"));
                }
            }
        }
        x
    }
}

/// The bookmark of a glossary entry in the list: `_Gls_<key>`, letters and digits only, at most 40 characters.
fn term_mark(key: &str) -> String {
    format!("_Gls_{}", key.chars().filter(char::is_ascii_alphanumeric).collect::<String>()).chars().take(40).collect()
}

/// A PNG's width and height in pixels (its IHDR chunk), None if it is not a PNG.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let be = |k: usize| u32::from_be_bytes([png[k], png[k + 1], png[k + 2], png[k + 3]]);
    Some((be(16), be(20)))
}

/// Inlines as plain text (a link's text, a picture's description).
fn plain(v: &[Inline]) -> String {
    v.iter()
        .map(|i| match i {
            Inline::Text(t) | Inline::Math(t) => t.clone(),
            Inline::Bold(v) | Inline::Italic(v) | Inline::Mono(v) | Inline::Note(v) => plain(v),
            Inline::Link { text, .. } => plain(text),
            Inline::Ref { label, .. } => label.clone(),
            Inline::Cite(_) | Inline::Break => String::new(),
            Inline::Term { key, form } => match form {
                TermForm::Text(t) => plain(t),
                _ => key.clone(),
            },
        })
        .collect()
}
