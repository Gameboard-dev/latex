//! The Word document (.docx), written by the plugin itself from the same output as the PDF (author, 2026-12-13: no
//! pandoc, "we lack control over the conversion"; DOCX is the format the assignment asks for).
//!
//! - read: the converter's .tex chapters, in main.tex's order, read back into a small document model, so the notes
//!   reach Word by the same conversion rules as they reach the PDF.
//! - The numbers LaTeX printed: sections, appendices, figures, tables and equations from the last build's `main.aux`,
//!   citation numbers from its `main.bbl` (cite), word counts from `wordcounts.tex`.
//! - cite: the bibliography in the official IEEE CSL style, through hayagriva.
//! - xml, package: WordprocessingML written into a copy of a Word template, whose styles, numbering, page setup,
//!   headers and footers the document then uses.
//!
//! - math: LaTeX maths as Word's own equations.
//! - wasm: the module's two calls, as the plugin makes them (it loads this module only when it writes a Word document,
//!   so that its size, mostly the bibliography's, is not on every start).
//!
//! Pure but for wasm.rs: no file access, so it runs and is tested natively; the plugin passes the files in.

pub mod cite;
pub mod math;
mod package;
pub mod read;
mod wasm;
mod xml;

use std::collections::HashMap;

/// What the document is made from: the output folder's files as text (the template as bytes).
pub struct Sources<'a> {
    /// main.tex.
    pub main: &'a str,
    /// An `\input`'s .tex by name (`3-introduction`), None when missing.
    pub input: &'a dyn Fn(&str) -> Option<String>,
    /// The last build's main.aux and main.bbl (empty when there is none yet).
    pub aux: &'a str,
    pub bbl: &'a str,
    /// The .bib.
    pub bib: &'a str,
    /// wordcounts.tex (`\wc@set{key}{n}` lines).
    pub counts: &'a str,
    /// A Word template (.docx or .dotx), or None for the module's own plain one.
    pub template: Option<&'a [u8]>,
    pub setup: read::Setup<'a>,
    /// A figure's picture as a PNG (in the plugin: the PDF LaTeX made of it, rasterised by Obsidian's pdf.js), None
    /// when there is none.
    pub pictures: &'a dyn Fn(&read::Picture) -> Option<Image>,
}

/// A picture for the document: PNG bytes and the resolution they were made at, which gives their printed size.
pub struct Image {
    pub png: Vec<u8>,
    pub dpi: f32,
}

/// The .docx's bytes and what could not be represented, one message each.
pub struct Written {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}

pub fn write(s: &Sources) -> Result<Written, String> {
    let template = match s.template {
        Some(bytes) => package::Template::read(bytes)?,
        None => package::Template::builtin(),
    };
    let (blocks, mut warnings) = read::document(s.main, s.input, &s.setup);
    let labels = aux_labels(s.aux);
    if labels.is_empty() {
        warnings.push("no main.aux from a LaTeX build: section, figure and equation numbers are counted, and references print ??".into());
    }
    let terms = read::terms(s.main, s.input, &s.setup);
    let cited = cited_keys(&blocks);
    let bib = cite::bibliography(s.bib, &cite::bbl_order(s.bbl), &cited, &mut warnings);
    let counts = word_counts(s.counts);
    let mut w = xml::Writer::new(&template, &labels, &bib, &counts, s.pictures, &terms);
    w.document(&blocks);
    warnings.append(&mut w.warnings);
    let bytes = template.write(&w)?;
    Ok(Written { bytes, warnings })
}

/// The figures' pictures the document needs, in its order, so that the plugin can make them before writing it.
pub fn pictures(main: &str, input: &dyn Fn(&str) -> Option<String>, setup: &read::Setup) -> Vec<read::Picture> {
    read::document(main, input, setup).0.into_iter().filter_map(|b| if let read::Block::Figure { picture, .. } = b { picture } else { None }).collect()
}

/// `\newlabel{label}{{number}{page}...}` lines of main.aux: label -> number as LaTeX printed it.
pub fn aux_labels(aux: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for l in aux.lines() {
        let Some(rest) = l.strip_prefix("\\newlabel{") else { continue };
        let Some((label, rest)) = rest.split_once('}') else { continue };
        if label.ends_with("@cref") {
            continue;
        }
        // {{1.2}{3}...}: the first group of the second argument
        if let Some(number) = rest.strip_prefix("{{").and_then(|r| read::group(&format!("{{{r}"), 0).map(|(n, _)| n.to_string())) {
            out.insert(label.to_string(), number.replace("\\relax ", "").trim().to_string());
        }
    }
    out
}

/// wordcounts.tex: key -> words.
fn word_counts(text: &str) -> Vec<(String, usize)> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("\\wc@set{"))
        .filter_map(|r| {
            let (k, n) = r.split_once("}{")?;
            Some((k.to_string(), n.trim_end_matches('}').parse().ok()?))
        })
        .collect()
}

/// Every key cited, in the order of the text (captions and footnotes where they stand).
fn cited_keys(blocks: &[read::Block]) -> Vec<String> {
    use read::{Block, Inline};
    fn walk(i: &[Inline], out: &mut Vec<String>) {
        for x in i {
            match x {
                Inline::Cite(c) => out.extend(c.items.iter().map(|i| i.key.clone())),
                Inline::Bold(v) | Inline::Italic(v) | Inline::Mono(v) | Inline::Note(v) => walk(v, out),
                Inline::Link { text, .. } => walk(text, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Heading { text, .. } | Block::Para(text) | Block::Quote(text) => walk(text, &mut out),
            Block::Item { label, text, .. } => {
                walk(label.as_deref().unwrap_or(&[]), &mut out);
                walk(text, &mut out);
            }
            Block::Figure { caption, .. } | Block::Listing { caption, .. } => walk(caption, &mut out),
            Block::Table { caption, rows, .. } => {
                walk(caption, &mut out);
                rows.iter().flatten().for_each(|c| walk(c, &mut out));
            }
            _ => {}
        }
    }
    out
}

/// A count as the preamble prints it (`\wc@format`): thousands separated by commas.
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aux_numbers() {
        let aux = "\\newlabel{sec:intro}{{1}{1}{Introduction}{section.1}{}}\n\\newlabel{app:power}{{A}{20}{x}{appendix.A}{}}\n\\newlabel{fig:x}{{3}{9}{A {nested} caption}{figure.caption.5}{}}\n\\newlabel{sec:intro@cref}{{[section][1][]1}{[1][1][]1}}\n";
        let l = aux_labels(aux);
        assert_eq!((l["sec:intro"].as_str(), l["app:power"].as_str(), l["fig:x"].as_str()), ("1", "A", "3"));
        assert_eq!(l.len(), 3);
    }

    #[test]
    fn counts_and_thousands() {
        assert_eq!(word_counts("% x\n\\wc@set{intro}{791}\n\\wc@set{method}{2554}\n"), [("intro".to_string(), 791), ("method".to_string(), 2554)]);
        assert_eq!((thousands(5242), thousands(791), thousands(1234567)), ("5,242".to_string(), "791".to_string(), "1,234,567".to_string()));
    }
}
