//! Which glossary entries and which appendix sections the document refers to, for the colours that the settings "Show
//! used glossary items" and "Show used appendix items" give their headings in Obsidian (shown.rs draws them). Nothing
//! here changes a note, a .tex or the PDF.
//!
//! Only a link that reaches the PDF counts: one in a note the PDF includes (a chapter turned off in the settings does
//! not count), outside `%% comments %%` and code blocks.
//! - A glossary entry is used when such a note links to it, or when an entry in use links to it (the glossary prints
//!   both, as the converter's Index::used_terms defines both).
//! - An appendix item is a heading after `^startappendices` with a label line under it (the headings a reference can
//!   name). It is used when another note refers to it, by its heading or by an id inside it (a table's, a figure's, an
//!   equation's), or to a part of it, a subsection, that is. The appendix's references to itself do not count, and the
//!   glossary's count only from its entries in use.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex_lite::Regex;

use crate::convert::{link_targets, rx, Index, Options};

rx!(HEADING, r"^(#{1,4}) (.*?)( \{-\})?$");
rx!(ID_LINE, r"^\^([A-Za-z0-9-]+)$");
rx!(UNNUMBERED, r"\s*\{-\}$");

/// The line that starts the appendices: the headings above it (the glossary's, the references') are not items.
const START: &str = "^startappendices";

/// Where an item is used from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use {
    /// The notes that link to it directly (names without .md), in the folder's order.
    pub notes: Vec<String>,
    /// A glossary entry: the entries in use that link to it. An appendix section: its parts that are referred to.
    pub through: Vec<String>,
}

impl Use {
    fn used(&self) -> bool {
        !self.notes.is_empty() || !self.through.is_empty()
    }
}

/// The items in use, by heading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub terms: HashMap<String, Use>,
    pub sections: HashMap<String, Use>,
}

/// A note of the folder: its name without .md, its text, and whether the PDF includes it.
pub struct Note<'a> {
    pub stem: &'a str,
    pub text: &'a str,
    pub included: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Glossary,
    Appendix,
}

/// An item's heading in a note: its line (from 0), whether it is used and why, for the colour and its tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub line: usize,
    pub heading: String,
    pub used: bool,
    pub why: String,
}

/// The text as the PDF has it, line for line: `%% comments %%` (over several lines too) and fenced code blocks blanked,
/// so that a link in them is not taken for one the PDF prints, and the line numbers stay those of the note.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut fence, mut comment) = (false, false);
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            out.push('\n');
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !comment && line.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let mut rest = line;
        loop {
            if comment {
                let Some(p) = rest.find("%%") else { break };
                comment = false;
                rest = &rest[p + 2..];
            }
            match rest.find("%%") {
                Some(p) => {
                    out.push_str(&rest[..p]);
                    comment = true;
                    rest = &rest[p + 2..];
                }
                None => {
                    out.push_str(rest);
                    break;
                }
            }
        }
    }
    out
}

/// An appendix item: its heading's line, its heading, the item it is part of, and the ids under it (its label's first).
struct Section {
    line: usize,
    heading: String,
    parent: Option<usize>,
    ids: Vec<String>,
}

/// The appendix's items, from its visible lines: each heading after `^startappendices` (or every heading, without
/// one) with a label line under it, and the ids that belong to it, those up to the next heading of its level or above.
fn sections(lines: &[&str]) -> Vec<Section> {
    let start = lines.iter().position(|l| l.trim() == START).map_or(0, |k| k + 1);
    let mut out: Vec<Section> = Vec::new();
    // the headings open at this line: (level, the item it is, if labelled)
    let mut open: Vec<(usize, Option<usize>)> = Vec::new();
    for k in start..lines.len() {
        if let Some(m) = HEADING.captures(lines[k]) {
            let level = m[1].len();
            while open.last().is_some_and(|(l, _)| *l >= level) {
                open.pop();
            }
            let labelled = lines.get(k + 1).is_some_and(|n| ID_LINE.is_match(n.trim_end()));
            let parent = open.iter().rev().find_map(|(_, i)| *i);
            let item = labelled.then(|| {
                out.push(Section { line: k, heading: m[2].trim().to_string(), parent, ids: Vec::new() });
                out.len() - 1
            });
            open.push((level, item));
        } else if let Some(m) = ID_LINE.captures(lines[k].trim_end()) {
            if let Some(i) = open.iter().rev().find_map(|(_, i)| *i) {
                out[i].ids.push(m[1].to_string());
            }
        }
    }
    out
}

fn push_once(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}

/// The entries in use and the appendix sections referred to (only those asked for: `terms`, `sections`). `glossary` and
/// `appendix` are the names of those notes, if the folder has them.
pub fn usage(notes: &[Note], glossary: Option<&str>, appendix: Option<&str>, terms: bool, sections_on: bool) -> Usage {
    let mut usage = Usage::default();
    if !terms && !sections_on {
        return usage;
    }
    let shown: Vec<String> = notes.iter().map(|n| visible(n.text)).collect();
    let note = |stem: Option<&str>| stem.and_then(|s| notes.iter().position(|n| n.stem == s));
    let (g, a) = (note(glossary), note(appendix));

    // the glossary: the entries the other notes link to, then those an entry in use links to, and so on
    let mut bodies: HashMap<String, String> = HashMap::new(); // an entry's visible text, by heading
    if let Some(g) = g {
        let name = notes[g].stem;
        let idx = Index::new([(format!("{name}.md").as_str(), notes[g].text)], &Options { glossary: name.to_string(), ..Options::default() });
        let mut heading: Option<String> = None;
        let level = crate::convert::glossary_level(&shown[g].split('\n').collect::<Vec<_>>());
        for l in shown[g].split('\n') {
            if let Some(h) = crate::convert::glossary_entry(l, level) {
                heading = Some(h.to_string());
            } else if l.starts_with('#') {
                heading = None; // the note's title or a letter group
            } else if let Some(h) = &heading {
                let body = bodies.entry(h.clone()).or_default();
                body.push_str(l);
                body.push('\n');
            }
        }
        let entries_in = |text: &str| -> Vec<String> {
            link_targets(text).into_iter().filter(|(n, _)| crate::convert::is_glossary(n, name)).filter_map(|(_, sub)| idx.entry_of(&sub)).collect()
        };
        for (k, n) in notes.iter().enumerate() {
            if k != g && n.included {
                for h in entries_in(&shown[k]) {
                    push_once(&mut usage.terms.entry(h).or_default().notes, n.stem);
                }
            }
        }
        let mut todo: Vec<String> = usage.terms.keys().cloned().collect();
        let mut seen: HashSet<String> = todo.iter().cloned().collect();
        while let Some(h) = todo.pop() {
            for e in entries_in(bodies.get(&h).map_or("", String::as_str)) {
                if e != h {
                    push_once(&mut usage.terms.entry(e.clone()).or_default().through, &h);
                    if seen.insert(e.clone()) {
                        todo.push(e);
                    }
                }
            }
        }
    }

    // the appendix: what the other notes refer to, by heading (a link to the appendix) or by id (any link: a label is
    // the document's, whichever note the link names)
    if let (Some(a), true) = (a, sections_on) {
        if notes[a].included {
            let name = notes[a].stem;
            let lines: Vec<&str> = shown[a].split('\n').collect();
            let secs = sections(&lines);
            let mut by_heading: HashMap<&str, usize> = HashMap::new();
            let mut by_id: HashMap<&str, usize> = HashMap::new();
            for (i, s) in secs.iter().enumerate() {
                by_heading.entry(s.heading.as_str()).or_insert(i);
                for id in &s.ids {
                    by_id.entry(id.as_str()).or_insert(i);
                }
            }
            let mut uses: Vec<Use> = vec![Use::default(); secs.len()];
            for (k, n) in notes.iter().enumerate() {
                if k == a || !n.included {
                    continue;
                }
                // the glossary's text only from its entries in use: the others are not printed
                let text = if Some(k) == g {
                    usage.terms.iter().filter(|(_, u)| u.used()).filter_map(|(h, _)| bodies.get(h)).cloned().collect::<Vec<_>>().join("\n")
                } else {
                    shown[k].clone()
                };
                for (target, sub) in link_targets(&text) {
                    let last = sub.rsplit('#').next().unwrap_or(&sub).trim();
                    let found = match last.strip_prefix('^') {
                        Some(id) => by_id.get(id),
                        None if target == name => by_heading.get(UNNUMBERED.replace(last, "").trim()),
                        None => None,
                    };
                    if let Some(&i) = found {
                        push_once(&mut uses[i].notes, n.stem);
                    }
                }
            }
            // a part referred to: every item it is part of is used through it
            for i in 0..secs.len() {
                if uses[i].notes.is_empty() {
                    continue;
                }
                let mut p = secs[i].parent;
                while let Some(j) = p {
                    push_once(&mut uses[j].through, &secs[i].heading);
                    p = secs[j].parent;
                }
            }
            for (s, u) in secs.into_iter().zip(uses) {
                if u.used() {
                    usage.sections.entry(s.heading).or_insert(u);
                }
            }
        }
    }
    if !terms {
        usage.terms.clear();
    }
    usage
}

/// The items of a note in a role, from its text (the editor's, as it is now): each with its line and its colour.
pub fn items(text: &str, role: Role, usage: &Usage) -> Vec<Item> {
    let shown = visible(text);
    let lines: Vec<&str> = shown.split('\n').collect();
    let heads: Vec<(usize, String)> = match role {
        Role::Glossary => {
            let level = crate::convert::glossary_level(&lines);
            lines.iter().enumerate().filter_map(|(k, l)| crate::convert::glossary_entry(l, level).map(|h| (k, h.to_string()))).collect()
        }
        Role::Appendix => sections(&lines).into_iter().map(|s| (s.line, s.heading)).collect(),
    };
    heads
        .into_iter()
        .map(|(line, heading)| {
            let (used, why) = describe(role, if role == Role::Glossary { usage.terms.get(&heading) } else { usage.sections.get(&heading) });
            Item { line, heading, used, why }
        })
        .collect()
}

/// The report's file in the output folder: what `report` writes, for reading outside Obsidian (by a script or an
/// assistant) without opening the notes.
pub const REPORT_FILE: &str = "used-items.json";

/// The glossary or the appendix note, for the report: its path in the vault, its saved text, whether the PDF includes it.
pub struct Part<'a> {
    pub path: String,
    pub text: &'a str,
    pub included: bool,
}

/// The report (REPORT_FILE): for the glossary and the appendix, every item with its heading, its line in the note (from
/// 1, as the note was last saved), whether it is used, and where from. One item to a line, so that a search for
/// `"used":false` lists the unused ones. No date in it, so the same usage gives the same text and the file is written
/// only when something changed.
pub fn report(glossary: Option<Part>, appendix: Option<Part>, usage: &Usage) -> String {
    // structs rather than json!, whose keys come out sorted: each line reads heading first
    #[derive(serde::Serialize)]
    struct Row<'a> {
        heading: &'a str,
        line: usize,
        used: bool,
        from: &'a [String],
        through: &'a [String],
    }
    #[derive(serde::Serialize)]
    struct Head<'a> {
        note: &'a str,
        included: bool,
        items: usize,
        used: usize,
        unused: usize,
    }
    fn json(v: &impl serde::Serialize) -> String {
        serde_json::to_string(v).unwrap_or_default()
    }
    let none = Use::default();
    let block = |part: Option<Part>, role: Role, list: &str| -> String {
        let Some(p) = part else { return "null".into() };
        let its = items(p.text, role, usage);
        let rows: Vec<String> = its
            .iter()
            .map(|it| {
                let u = if role == Role::Glossary { usage.terms.get(&it.heading) } else { usage.sections.get(&it.heading) }.unwrap_or(&none);
                json(&Row { heading: &it.heading, line: it.line + 1, used: it.used, from: &u.notes, through: &u.through })
            })
            .collect();
        let used = its.iter().filter(|i| i.used).count();
        let head = json(&Head { note: &p.path, included: p.included, items: its.len(), used, unused: its.len() - used });
        let body = if rows.is_empty() { String::new() } else { format!("\n    {}\n  ", rows.join(",\n    ")) };
        // the head's object, its closing brace replaced by the list (its last field is a number, so the brace is its own)
        format!("{},\n    \"{list}\": [{body}]}}", head.trim_end_matches('}'))
    };
    let about = "Written by the LaTeX plugin whenever a note of the notes folder is saved: which glossary entries and which appendix sections the PDF refers to. Only links that reach the PDF count (from notes it includes, outside %% comments %% and code blocks). A glossary entry is used when such a note links to it ('from'), or when an entry in use links to it ('through': the glossary prints both). An appendix item is a labelled heading after ^startappendices, used when another note refers to it, to a table, figure or equation in it ('from'), or to one of its subsections ('through'). 'line' counts from 1 in the note as last saved. Do not edit: the plugin rewrites this file.";
    format!(
        "{{\n  \"about\": {},\n  \"glossary\": {},\n  \"appendix\": {}\n}}\n",
        serde_json::Value::from(about),
        block(glossary, Role::Glossary, "entries"),
        block(appendix, Role::Appendix, "sections")
    )
}

/// A heading as Reading view gives it (`data-heading`), as `items` names it: without ` {-}`, trimmed.
pub fn heading_key(heading: &str) -> String {
    UNNUMBERED.replace(heading.trim(), "").trim().to_string()
}

/// Whether an item is used, and the tooltip that says where from.
fn describe(role: Role, u: Option<&Use>) -> (bool, String) {
    let list = |v: &[String]| v.join(", ");
    match (role, u) {
        (_, Some(u)) if !u.notes.is_empty() => {
            let verb = if role == Role::Glossary { "Linked from" } else { "Referred to from" };
            (true, format!("{verb} {}", list(&u.notes)))
        }
        (Role::Glossary, Some(u)) if !u.through.is_empty() => (true, format!("Printed because the entries in use link to it: {}", list(&u.through))),
        (Role::Appendix, Some(u)) if !u.through.is_empty() => (true, format!("Its parts are referred to: {}", list(&u.through))),
        (Role::Glossary, _) => (false, "No note in the PDF links to this entry".into()),
        (Role::Appendix, _) => (false, "No note in the PDF refers to this section".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n<'a>(stem: &'a str, text: &'a str) -> Note<'a> {
        Note { stem, text, included: true }
    }

    const GLOSSARY: &str = "# AUC\n**Long form:** area under the curve\n\nSee [[8-glossary#^tpr|TPR]].\n\n# TPR\n^tpr\n\nTrue rate.\n\n# FAR\nSee [[8-glossary#TPR|TPR]] and [[9-appendix#Pilot|the pilot]].\n\n# Unused\nNothing.\n";

    #[test]
    fn visible_blanks_comments_and_code() {
        let t = "a %%x [[g#A]]%% b\n%% one\n[[g#B]]\ntwo %%c\n```python\n# not a heading [[g#C]]\n```\nd\r\n";
        assert_eq!(visible(t), "a  b\n\n\nc\n\n\n\nd\n");
        assert_eq!(visible(t).split('\n').count(), t.split('\n').count());
    }

    #[test]
    fn glossary_direct_through_and_comments() {
        let notes = [
            n("3-introduction", "The [[8-glossary#AUC|AUC]]. %%[flag] [[8-glossary#Unused|x]]%%\n"),
            n("5-methodology", "The [AUC](8-glossary.md#AUC).\n"),
            n("8-glossary", GLOSSARY),
        ];
        let u = usage(&notes, Some("8-glossary"), None, true, false);
        assert_eq!(u.terms["AUC"].notes, ["3-introduction", "5-methodology"]);
        assert_eq!(u.terms["TPR"], Use { notes: vec![], through: vec!["AUC".into()] }); // by its id, from an entry in use
        assert!(!u.terms.contains_key("Unused")); // only in a comment
        assert!(!u.terms.contains_key("FAR")); // links to TPR, but is not used itself
        let it = items(GLOSSARY, Role::Glossary, &u);
        let colours: Vec<(&str, bool)> = it.iter().map(|i| (i.heading.as_str(), i.used)).collect();
        assert_eq!(colours, [("AUC", true), ("TPR", true), ("FAR", false), ("Unused", false)]);
        assert_eq!(it[0].line, 0);
        assert_eq!(it[0].why, "Linked from 3-introduction, 5-methodology");
        assert!(it[1].why.contains("AUC"));
    }

    /// A glossary note elsewhere in the vault with letter groups (Glossary/Terms): its ### entries are the items, the
    /// title and letters are not, and links by name or path count.
    #[test]
    fn glossary_with_letter_groups() {
        let terms = "# Terms\n\nIntro, see [[Terms#SNR|SNR]].\n\n## S\n\n### SNR\n\nSignal.\n\n### Spread\n\nUnused.\n";
        let notes = [n("3-introduction", "The [[Glossary/Terms#SNR|SNR]].\n"), n("Terms", terms)];
        let u = usage(&notes, Some("Terms"), None, true, false);
        assert_eq!(u.terms.keys().collect::<Vec<_>>(), ["SNR"]);
        let it = items(terms, Role::Glossary, &u);
        assert_eq!(it.iter().map(|i| (i.line, i.heading.as_str(), i.used)).collect::<Vec<_>>(), [(6, "SNR", true), (10, "Spread", false)]);
    }

    #[test]
    fn a_note_left_out_does_not_count() {
        let notes = [Note { stem: "6-results", text: "[[8-glossary#AUC|AUC]]", included: false }, n("8-glossary", GLOSSARY)];
        assert!(usage(&notes, Some("8-glossary"), None, true, false).terms.is_empty());
    }

    const APPENDIX: &str = "# Glossary {-}\n^sec--glossary\n\n^printterms\n\n# Appendices {-}\n^app--appendices\n\n^startappendices\n\n## Datasets\n^app--datasets\n\nTable [[#^tab--withheld|tab:withheld]].\n\n| a |\n| - |\n\n^tab--data\n\n## Procedures\n^app--procedures\n\n```python\n# a comment, not a heading\n```\n\n### Toolchain\n^app--toolchain\n\n#### Unlabelled run-in\n\n^eq--x\n\n### Pilot\n^app--pilot\n\n## Withheld\n^app--withheld\n\n^tab--withheld\n";

    #[test]
    fn appendix_items() {
        let notes = [
            n("5-methodology", "See Appendix [[9-appendix#Toolchain|Toolchain]] and Table [[9-appendix#^tab--data|tab:data]].\n"),
            n("7-discussion", "Equation [[#^eq--x|eq:x]].\n"),
            n("8-glossary", GLOSSARY),
            n("9-appendix", APPENDIX),
        ];
        let u = usage(&notes, Some("8-glossary"), Some("9-appendix"), false, true);
        assert!(u.terms.is_empty()); // not asked for
        let it = items(APPENDIX, Role::Appendix, &u);
        let colours: Vec<(&str, bool)> = it.iter().map(|i| (i.heading.as_str(), i.used)).collect();
        // the headings before ^startappendices and the unlabelled one are not items; Withheld is referred to only by
        // the appendix itself; Pilot only by FAR, a glossary entry not in use
        assert_eq!(colours, [("Datasets", true), ("Procedures", true), ("Toolchain", true), ("Pilot", false), ("Withheld", false)]);
        assert_eq!(u.sections["Toolchain"].notes, ["5-methodology", "7-discussion"]); // by heading; by an id under it
        assert_eq!(u.sections["Procedures"], Use { notes: vec![], through: vec!["Toolchain".into()] });
        assert_eq!(it[0].line, 10);
        // FAR in use: the glossary's link to the pilot counts
        let notes2 = [n("5-methodology", "[[8-glossary#FAR|FAR]]"), n("8-glossary", GLOSSARY), n("9-appendix", APPENDIX)];
        assert_eq!(usage(&notes2, Some("8-glossary"), Some("9-appendix"), false, true).sections["Pilot"].notes, ["8-glossary"]);
        // the appendix left out: nothing in it is used
        let notes3 = [n("5-methodology", "[[9-appendix#Toolchain|T]]"), Note { stem: "9-appendix", text: APPENDIX, included: false }];
        assert!(usage(&notes3, None, Some("9-appendix"), false, true).sections.is_empty());
    }

    #[test]
    fn report_lists_every_item() {
        let notes = [n("5-methodology", "[[8-glossary#AUC|AUC]], [[9-appendix#Toolchain|T]]"), n("8-glossary", GLOSSARY), n("9-appendix", APPENDIX)];
        let u = usage(&notes, Some("8-glossary"), Some("9-appendix"), true, true);
        let part = |path: &str, text| Some(Part { path: path.into(), text, included: true });
        let r = report(part("LaTeX/8-glossary.md", GLOSSARY), part("LaTeX/9-appendix.md", APPENDIX), &u);
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!((v["glossary"]["items"].as_u64(), v["glossary"]["used"].as_u64(), v["glossary"]["unused"].as_u64()), (Some(4), Some(2), Some(2)));
        assert_eq!(v["glossary"]["note"], "LaTeX/8-glossary.md");
        let auc = &v["glossary"]["entries"][0];
        assert_eq!((auc["heading"].as_str(), auc["line"].as_u64(), auc["used"].as_bool()), (Some("AUC"), Some(1), Some(true)));
        assert_eq!(auc["from"], serde_json::json!(["5-methodology"]));
        assert_eq!(v["glossary"]["entries"][1]["through"], serde_json::json!(["AUC"]));
        assert_eq!(v["appendix"]["sections"][1]["heading"], "Procedures");
        assert_eq!(v["appendix"]["sections"][1]["through"], serde_json::json!(["Toolchain"]));
        // one item to a line, heading first, so that a search finds the unused ones
        assert!(r.lines().any(|l| l.trim_start().starts_with(r#"{"heading":"Unused","line":"#) && l.contains(r#""used":false"#)));
        // no glossary note, an empty appendix
        let r = report(None, part("a.md", "# Appendices\n"), &Usage::default());
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert!(v["glossary"].is_null());
        assert_eq!(v["appendix"]["sections"], serde_json::json!([]));
    }

    #[test]
    fn heading_keys() {
        assert_eq!(heading_key(" Appendices {-} "), "Appendices");
        assert_eq!(heading_key("Pilot"), "Pilot");
    }
}
