//! Citations and the bibliography for the Word document.
//!
//! - **Numbers** are biber's: the order of the last LaTeX build's `main.bbl` (with `sorting=none`, the order of first
//!   citation in the PDF), so `[7]` in Word is `[7]` in the PDF. A key cited since that build, and so not in it, is
//!   numbered after the others.
//! - **Entries** are the official IEEE style of the Citation Style Language project (assets/csl/ieee.csl, the file
//!   Zotero uses), rendered by hayagriva with the official en-US locale (assets/csl/locales-en-US.xml).
//! - **In the text** a citation is printed as the PDF prints it (author, 2026-12-13: "[2, 7]" as in the PDF), i.e. as
//!   biblatex's numeric style of the example preamble does: one pair of brackets around the numbers, a postnote after
//!   its number (`[8, p. 27]`), a prenote before it, and a narrative citation (`\citet`) as the authors' family names
//!   (up to two, else the first and "et al.", the preamble's `maxcitenames=2`) before the brackets.

use std::collections::HashMap;

use hayagriva::citationberg::{FontStyle, FontVariant, FontWeight, IndependentStyle, Locale, LocaleFile, VerticalAlign};
use hayagriva::{BibliographyDriver, BibliographyRequest, CitationItem, CitationRequest, ElemChild, ElemChildren, Entry, Library};

/// The official IEEE style and its locale (CC BY-SA 3.0, the Citation Style Language project; see the licences).
const IEEE: &str = include_str!("../assets/csl/ieee.csl");
const LOCALE_EN_US: &str = include_str!("../assets/csl/locales-en-US.xml");

/// A piece of a rendered entry: its text and formatting, and the URL when it is a link.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub italic: bool,
    pub bold: bool,
    pub small_caps: bool,
    pub sup: bool,
    pub sub: bool,
    pub url: Option<String>,
}

pub struct Bibliography {
    /// Key -> number.
    pub number: HashMap<String, usize>,
    /// The entries in their order: (key, number label such as "[1]", the entry's runs).
    pub entries: Vec<(String, String, Vec<Run>)>,
    /// Key -> the names a narrative citation prints.
    pub names: HashMap<String, String>,
}

/// The keys of `main.bbl` in its order (`\entry{key}{type}{...}`).
pub fn bbl_order(bbl: &str) -> Vec<String> {
    bbl.lines()
        .filter_map(|l| l.trim_start().strip_prefix("\\entry{"))
        .filter_map(|r| r.split('}').next())
        .map(String::from)
        .collect()
}

/// The bibliography of the keys `cited` (in the order of the text), numbered by `order` (main.bbl's keys) first.
pub fn bibliography(bib: &str, order: &[String], cited: &[String], warn: &mut Vec<String>) -> Bibliography {
    let lib = library(bib, warn);
    let style = IndependentStyle::from_xml(IEEE).expect("the bundled IEEE style parses");
    let locales: Vec<Locale> = vec![LocaleFile::from_xml(LOCALE_EN_US).expect("the bundled locale parses").into()];

    let mut keys: Vec<&str> = Vec::new();
    let cited_set: std::collections::HashSet<&str> = cited.iter().map(String::as_str).collect();
    for k in order.iter().map(String::as_str).filter(|k| cited_set.contains(k)) {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    let mut late: Vec<&str> = Vec::new();
    for k in cited.iter().map(String::as_str).filter(|k| !keys.contains(k)) {
        if !late.contains(&k) {
            late.push(k);
        }
    }
    if !late.is_empty() && !order.is_empty() {
        warn.push(format!("cited since the last LaTeX build, numbered after the others until the next build: {}", late.join(", ")));
    }
    for k in late {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }

    let mut driver = BibliographyDriver::new();
    let mut found = Vec::new();
    for k in &keys {
        match lib.get(k) {
            Some(e) => {
                driver.citation(CitationRequest::from_items(vec![CitationItem::with_entry(e)], &style, &locales));
                found.push(*k);
            }
            None => warn.push(format!("{k}: cited but not in the .bib, printed as [?]")),
        }
    }
    let rendered = driver.finish(BibliographyRequest::new(&style, None, &locales));
    let mut out = Bibliography { number: HashMap::new(), entries: Vec::new(), names: HashMap::new() };
    for (n, item) in rendered.bibliography.map(|b| b.items).unwrap_or_default().into_iter().enumerate() {
        let label = item.first_field.as_ref().map(plain).unwrap_or_else(|| format!("[{}]", n + 1));
        let mut runs = Vec::new();
        children(&item.content, &mut runs);
        out.number.insert(item.key.clone(), n + 1);
        out.entries.push((item.key, label, runs));
    }
    for k in found {
        if let Some(e) = lib.get(k) {
            out.names.insert(k.to_string(), names(e));
        }
    }
    out
}

/// The .bib's entries; an entry hayagriva cannot read is reported and left out, not the whole file.
fn library(bib: &str, warn: &mut Vec<String>) -> Library {
    let mut lib = Library::new();
    let parsed = match biblatex::Bibliography::parse(bib) {
        Ok(b) => b,
        Err(e) => {
            warn.push(format!("the .bib could not be read: {e}"));
            return lib;
        }
    };
    for entry in parsed.iter() {
        match Entry::try_from(entry) {
            Ok(e) => lib.push(&e),
            Err(e) => warn.push(format!("{}: left out of the bibliography: {e}", entry.key)),
        }
    }
    lib
}

/// The family names a narrative citation prints: one or two names, or the first and "et al.".
fn names(e: &Entry) -> String {
    let persons = e.authors().or_else(|| e.editors()).unwrap_or(&[]);
    let family: Vec<&str> = persons.iter().map(|p| p.name.as_str()).collect();
    match family.as_slice() {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, ..] => format!("{a} et al."),
    }
}

fn plain(c: &ElemChild) -> String {
    let mut s = String::new();
    let _ = c.write_buf(&mut s, hayagriva::BufWriteFormat::Plain);
    s
}

fn children(c: &ElemChildren, out: &mut Vec<Run>) {
    for child in &c.0 {
        match child {
            ElemChild::Text(f) => out.push(run(&f.text, &f.formatting, None)),
            ElemChild::Link { text, url } => out.push(run(&text.text, &text.formatting, Some(url.clone()))),
            ElemChild::Elem(e) => children(&e.children, out),
            ElemChild::Markup(m) => out.push(Run { text: m.clone(), ..Run::default() }),
            ElemChild::Transparent { .. } => {}
        }
    }
}

fn run(text: &str, f: &hayagriva::Formatting, url: Option<String>) -> Run {
    Run {
        text: text.to_string(),
        italic: f.font_style == FontStyle::Italic,
        bold: f.font_weight == FontWeight::Bold,
        small_caps: f.font_variant == FontVariant::SmallCaps,
        sup: f.vertical_align == VerticalAlign::Sup,
        sub: f.vertical_align == VerticalAlign::Sub,
        url,
    }
}

/// A citation in the text, as the PDF prints it: `[2, 7]`, `[8, p. 27]`, `[see 3]`, or for a narrative citation
/// `Hooker et al. [10]`. Each number links to its entry (bookmark `_Bib<n>`).
pub fn in_text(cite: &crate::read::Cite, bib: &Bibliography) -> (String, Vec<(String, Option<usize>)>) {
    // (text before the brackets, the bracket's pieces: text and the number they link to)
    let mut lead = String::new();
    if cite.narrative {
        let names: Vec<&str> = cite.items.iter().filter_map(|i| bib.names.get(&i.key)).map(String::as_str).collect();
        lead = names.join(", ");
        if !lead.is_empty() {
            lead.push('\u{a0}');
        }
    }
    let mut pieces: Vec<(String, Option<usize>)> = vec![("[".into(), None)];
    for (k, item) in cite.items.iter().enumerate() {
        if k > 0 {
            pieces.push((", ".into(), None));
        }
        if !item.pre.is_empty() {
            pieces.push((format!("{} ", item.pre), None));
        }
        match bib.number.get(&item.key) {
            Some(n) => pieces.push((n.to_string(), Some(*n))),
            None => pieces.push(("?".into(), None)),
        }
        if !item.post.is_empty() {
            pieces.push((format!(", {}", item.post), None));
        }
    }
    pieces.push(("]".into(), None));
    (lead, pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{Cite, CiteItem};

    const BIB: &str = r#"
@article{one, author = {Smith, John and Jones, Ann and Brown, Bo}, title = {The First}, journal = {Journal of Tests}, volume = {3}, number = {2}, pages = {10--20}, year = {2020}, month = mar}
@book{two, author = {Doe, Jane}, title = {A Book}, publisher = {Press}, address = {York}, year = {2019}}
@online{three, author = {{An Organisation}}, title = {A Page}, url = {https://example.org/page}, urldate = {2026-12-11}}
"#;

    fn item(key: &str, pre: &str, post: &str) -> CiteItem {
        CiteItem { key: key.into(), pre: pre.into(), post: post.into() }
    }

    #[test]
    fn numbers_follow_the_bbl_and_entries_are_ieee() {
        let mut w = Vec::new();
        let order = bbl_order("  \\entry{two}{book}{}\n  \\entry{one}{article}{}\n");
        let b = bibliography(BIB, &order, &["one".into(), "two".into(), "three".into(), "missing".into()], &mut w);
        assert_eq!((b.number["two"], b.number["one"], b.number["three"]), (1, 2, 3));
        assert!(w.iter().any(|x| x.contains("three")), "{w:?}");
        assert!(w.iter().any(|x| x.starts_with("missing:")), "{w:?}");
        let text = |n: usize| b.entries[n].2.iter().map(|r| r.text.as_str()).collect::<String>();
        assert_eq!(b.entries[1].1, "[2]");
        assert_eq!(text(1), "J. Smith, A. Jones, and B. Brown, \u{201c}The First,\u{201d} Journal of Tests, vol. 3, no. 2, pp. 10\u{2013}20, Mar. 2020.");
        assert!(b.entries[1].2.iter().any(|r| r.italic && r.text == "Journal of Tests"));
        assert!(b.entries[2].2.iter().any(|r| r.url.as_deref() == Some("https://example.org/page")), "{:?}", b.entries[2]);
    }

    #[test]
    fn in_text_as_the_pdf_prints_it() {
        let mut w = Vec::new();
        let b = bibliography(BIB, &[], &["one".into(), "two".into(), "three".into()], &mut w);
        let flat = |c: &Cite| {
            let (lead, p) = in_text(c, &b);
            format!("{lead}{}", p.iter().map(|x| x.0.as_str()).collect::<String>())
        };
        assert_eq!(flat(&Cite { items: vec![item("one", "", ""), item("three", "", "")], narrative: false }), "[1, 3]");
        assert_eq!(flat(&Cite { items: vec![item("two", "see", "p.\u{a0}4")], narrative: false }), "[see 2, p.\u{a0}4]");
        assert_eq!(flat(&Cite { items: vec![item("one", "", "")], narrative: true }), "Smith et al.\u{a0}[1]");
        assert_eq!(flat(&Cite { items: vec![item("nope", "", "")], narrative: false }), "[?]");
    }
}
