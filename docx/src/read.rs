//! The converter's .tex read back into a small document model for the Word document.
//!
//! The input is not LaTeX in general but what convert.rs writes (docs/conversion.md): one paragraph per line, a heading
//! and its `\label` on lines of their own, lists, floats and displayed maths as environments over several lines, and
//! the commands of the example preamble. Reading that output, rather than the notes, keeps one set of conversion rules
//! (author, 2026-12-13: "one set of rules"): a glossary link, a labelled list or a left-out companion link reaches
//! Word exactly as it reaches the PDF. LaTeX the notes hold themselves (`$x$`, `\%`) passes through the converter and
//! is read here too. Whatever has no rule is kept as text and reported.

/// Text inside a paragraph.
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    Mono(Vec<Inline>),
    Cite(Cite),
    /// `\ref{label}` (or `\eqref`, printed in parentheses): the number LaTeX gave the label.
    Ref { label: String, eq: bool },
    /// Inline maths, as written.
    Math(String),
    /// A footnote.
    Note(Vec<Inline>),
    Link { url: String, text: Vec<Inline> },
    /// `\\`: a line break.
    Break,
    /// A glossary entry used in the text (`\gls{key}` and its forms): printed as the entry's text (TermDef).
    Term { key: String, form: TermForm },
}

/// How a glossary entry is printed in the text: `\gls`, `\Gls`, `\glspl`, `\Glspl`, or `\glslink{key}{text}`.
#[derive(Clone, Debug, PartialEq)]
pub enum TermForm {
    Plain,
    Capital,
    Plural,
    CapitalPlural,
    Text(Vec<Inline>),
}

/// A glossary entry as the glossary's .tex defines it, `\term[text]{key}{name}{long form}{description}` (the
/// example preamble's command; `termCommand` in data.json): what the text prints, and what the list prints.
#[derive(Clone, Debug, PartialEq)]
pub struct TermDef {
    pub key: String,
    pub name: Vec<Inline>,
    pub text: Vec<Inline>,
    pub long: Vec<Inline>,
    pub description: Vec<Inline>,
}

/// One citation command: its keys, each with its prenote and postnote, and whether it names the authors (`\citet`).
#[derive(Clone, Debug, PartialEq)]
pub struct Cite {
    pub items: Vec<CiteItem>,
    pub narrative: bool,
    /// `\Citet` (`\Textcite`): the first letter capitalised, a name's prefix at the start of a sentence ("Van Dijk").
    pub capital: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CiteItem {
    pub key: String,
    pub pre: String,
    pub post: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// `\section` (1) to `\paragraph` (4). `numbered` is false for the starred forms; `appendix` after
    /// `\startappendices`, where LaTeX letters the sections.
    Heading { level: u8, numbered: bool, appendix: bool, label: Option<String>, text: Vec<Inline> },
    Para(Vec<Inline>),
    /// A list item; `depth` from 0, `start` on the first item of a list (numbering restarts there).
    Item { ordered: bool, depth: u8, start: bool, label: Option<Vec<Inline>>, text: Vec<Inline> },
    Quote(Vec<Inline>),
    /// Displayed maths, as written (the environment's body), and its label when numbered.
    Display { tex: String, label: Option<String> },
    Figure { label: Option<String>, caption: Vec<Inline>, picture: Option<Picture> },
    /// A table: its rows of cells, how many rows are its header (above `\midrule`), each column's alignment (`l`, `c`,
    /// `r`, from the column specification), its size command (`small`, `scriptsize` ...), and whether it spans the line
    /// (tabularx).
    Table { label: Option<String>, caption: Vec<Inline>, rows: Vec<Vec<Vec<Inline>>>, header: usize, align: Vec<char>, size: Option<String>, wide: bool },
    /// A code listing (`listingEnv`): its label and caption.
    Listing { label: Option<String>, caption: Vec<Inline> },
    /// `\printwordcount{key}` under a heading.
    WordCount(String),
    /// The title page: the `\newcommand{\tp<Field>}{...}` values before `\maketitlepage`.
    TitlePage(Vec<(String, String)>),
    Contents,
    ListOfFigures,
    ListOfTables,
    References,
    Terms,
    PageBreak,
    /// `\pagenumbering{arabic}`: the front matter ends, the main body begins.
    BodyStarts,
}

/// A figure's picture: where it is (the chapter's .tex name and its place among that chapter's pictures, from 0, as
/// TikZ externalisation numbers them) and what it is (a TikZ picture's source, or an `\includegraphics` file).
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub file: String,
    pub index: usize,
    pub label: Option<String>,
    pub tikz: Option<String>,
    pub graphics: Option<String>,
}

/// A line `expand` puts where an `\input` file starts and ends, so that each figure knows its chapter.
const FILE_START: &str = "\u{0}file ";
const FILE_END: &str = "\u{0}end";

/// What the reader needs besides the text: the labelled lists' commands (`lists` in data.json: id prefix, command,
/// label prefix) and the title page's command prefix and maker.
pub struct Setup<'a> {
    pub lists: &'a [(String, String, String)],
    pub title_prefix: &'a str,
    pub make_title: &'a str,
    pub listing_env: &'a str,
    /// The glossary entry command (`term`).
    pub term: &'a str,
}

/// The document: main.tex's body with every `\input` read in its place (`input` gives a file's text by name, None if
/// it is missing). The preamble's inputs (before `\begin{document}`) are not read.
pub fn document(main: &str, input: &dyn Fn(&str) -> Option<String>, setup: &Setup) -> (Vec<Block>, Vec<String>) {
    let mut r = Reader { setup, blocks: Vec::new(), warn: Vec::new(), appendix: false, fields: Vec::new(), files: Vec::new() };
    let mut lines = Vec::new();
    let body = main.split_once("\\begin{document}").map_or(main, |(_, b)| b);
    let body = body.split("\\end{document}").next().unwrap_or(body);
    r.expand(body, input, &mut lines, 0);
    r.blocks_of(&lines);
    (r.blocks, r.warn)
}

/// The glossary's entries: the `\term` lines of the files main.tex reads before `\begin{document}` (the glossary's
/// .tex is read in the preamble, its entries being definitions).
pub fn terms(main: &str, input: &dyn Fn(&str) -> Option<String>, setup: &Setup) -> Vec<TermDef> {
    let mut r = Reader { setup, blocks: Vec::new(), warn: Vec::new(), appendix: false, fields: Vec::new(), files: Vec::new() };
    let preamble = main.split("\\begin{document}").next().unwrap_or("");
    let mut lines = Vec::new();
    r.expand(preamble, input, &mut lines, 0);
    let cmd = format!("\\{}", setup.term);
    let mut out = Vec::new();
    for l in &lines {
        let Some(rest) = l.trim().strip_prefix(cmd.as_str()) else { continue };
        let (text, at) = match bracket(rest, 0) {
            Some((t, e)) => (Some(t.to_string()), e),
            None => (None, 0),
        };
        let mut args = Vec::new();
        let mut at = at;
        while args.len() < 4 {
            let Some((g, e)) = group(rest, at) else { break };
            args.push(g.to_string());
            at = e;
        }
        if args.len() < 4 {
            continue;
        }
        let name = r.inline(&args[1]);
        out.push(TermDef {
            key: args[0].clone(),
            text: text.map(|t| r.inline(&t)).unwrap_or_else(|| name.clone()),
            name,
            long: r.inline(&args[2]),
            description: r.inline(&args[3]),
        });
    }
    out
}

/// One piece of text (a title-page field), read as a paragraph's text is.
pub fn inline_text(s: &str) -> Vec<Inline> {
    let setup = Setup { lists: &[], title_prefix: "", make_title: "", listing_env: "", term: "term" };
    Reader { setup: &setup, blocks: Vec::new(), warn: Vec::new(), appendix: false, fields: Vec::new(), files: Vec::new() }.inline(s)
}

struct Reader<'a> {
    setup: &'a Setup<'a>,
    blocks: Vec<Block>,
    warn: Vec<String>,
    appendix: bool,
    fields: Vec<(String, String)>,
    /// The `\input` files being read, innermost last, with the pictures seen in each so far.
    files: Vec<(String, usize)>,
}

/// The text of a line before its comment (an unescaped `%`), trimmed at the end.
fn uncomment(l: &str) -> &str {
    let b = l.as_bytes();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'%' => return l[..k].trim_end(),
            _ => k += 1,
        }
    }
    l.trim_end()
}

/// `{...}` at `at` (which must be `{`): its inside and the index after it. Escaped braces do not count.
pub fn group(s: &str, at: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    if b.get(at) != Some(&b'{') {
        return None;
    }
    let (mut depth, mut k) = (0usize, at);
    while k < b.len() {
        match b[k] {
            b'\\' => k += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[at + 1..k], k + 1));
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// `[...]` at `at`: its inside and the index after it (braces inside are skipped over).
fn bracket(s: &str, at: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    if b.get(at) != Some(&b'[') {
        return None;
    }
    let mut k = at + 1;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 1,
            b'{' => k = group(s, k)?.1 - 1,
            b']' => return Some((&s[at + 1..k], k + 1)),
            _ => {}
        }
        k += 1;
    }
    None
}

/// The command at the start of `s` (`\name` or `\name*`) and its first `{...}` argument, if `s` is only that.
fn command_arg<'s>(s: &'s str, name: &str) -> Option<&'s str> {
    let rest = s.strip_prefix('\\')?.strip_prefix(name)?;
    let (inside, end) = group(rest, 0)?;
    rest[end..].trim().is_empty().then_some(inside)
}

impl Reader<'_> {
    /// The lines of `text`, comments removed, each `\input{x}` replaced by x's lines; a file whose first command is
    /// `\endinput` (a chapter left out of the PDF) gives nothing.
    fn expand(&mut self, text: &str, input: &dyn Fn(&str) -> Option<String>, out: &mut Vec<String>, depth: usize) {
        for raw in text.replace("\r\n", "\n").split('\n') {
            let l = uncomment(raw);
            let t = l.trim();
            if t.starts_with("\\endinput") {
                return;
            }
            if let Some(name) = command_arg(t, "input").or_else(|| command_arg(t, "include")) {
                match input(name) {
                    Some(sub) if depth < 8 => {
                        out.push(format!("{FILE_START}{name}"));
                        self.expand(&sub, input, out, depth + 1);
                        out.push(FILE_END.to_string());
                    }
                    Some(_) => self.warn.push(format!("\\input{{{name}}}: nested too deeply, left out")),
                    None => self.warn.push(format!("\\input{{{name}}}: no such file in the output folder, left out")),
                }
                continue;
            }
            if raw.trim().is_empty() || !t.is_empty() {
                out.push(l.to_string());
            }
        }
    }

    fn blocks_of(&mut self, lines: &[String]) {
        let mut k = 0;
        let mut lists: Vec<(bool, bool)> = Vec::new(); // (ordered, no item yet) per open list
        while k < lines.len() {
            let t = lines[k].trim();
            k += 1;
            if t.is_empty() {
                continue;
            }
            if let Some(name) = lines[k - 1].strip_prefix(FILE_START) {
                self.files.push((name.to_string(), 0));
                continue;
            }
            if lines[k - 1] == FILE_END {
                self.files.pop();
                continue;
            }
            // environments over several lines
            if let Some(env) = t.strip_prefix("\\begin{").and_then(|r| r.split('}').next()) {
                match env {
                    "itemize" | "enumerate" => {
                        lists.push((env == "enumerate", true));
                        continue;
                    }
                    "figure" | "figure*" | "table" | "table*" => {
                        let (body, next) = environment(lines, k, env);
                        k = next;
                        self.float(env.starts_with("figure"), &body);
                        continue;
                    }
                    "equation" | "equation*" | "align" | "align*" | "gather" | "gather*" | "multline" | "multline*" => {
                        let (body, next) = environment(lines, k, env);
                        k = next;
                        self.display(env, &body);
                        continue;
                    }
                    "quote" | "quotation" => {
                        let (body, next) = environment(lines, k, env);
                        k = next;
                        for l in body.iter().filter(|l| !l.trim().is_empty()) {
                            let text = self.inline(l.trim());
                            self.blocks.push(Block::Quote(text));
                        }
                        continue;
                    }
                    e if e == self.setup.listing_env => {
                        let (body, next) = environment(lines, k, env);
                        k = next;
                        let (caption, label) = self.caption_label(&body);
                        self.blocks.push(Block::Listing { label, caption });
                        continue;
                    }
                    _ => {}
                }
            }
            if t.starts_with("\\end{itemize}") || t.starts_with("\\end{enumerate}") {
                lists.pop();
                continue;
            }
            if let Some(rest) = t.strip_prefix("\\item") {
                self.item(rest, &mut lists);
                continue;
            }
            if t == "\\[" || t.starts_with("\\[") {
                // \[ on its own line, the maths, \] on its own line; or all on one line
                let mut tex = t[2..].to_string();
                while !tex.trim_end().ends_with("\\]") && k < lines.len() {
                    tex.push('\n');
                    tex.push_str(lines[k].trim());
                    k += 1;
                }
                let tex = tex.trim_end().trim_end_matches("\\]").trim().to_string();
                self.blocks.push(Block::Display { tex, label: None });
                continue;
            }
            self.line(t);
        }
    }

    /// One line outside environments: a heading, a document command, or a paragraph.
    fn line(&mut self, t: &str) {
        for (cmd, level) in [("section", 1u8), ("subsection", 2), ("subsubsection", 3), ("paragraph", 4)] {
            if let Some(rest) = t.strip_prefix('\\').and_then(|r| r.strip_prefix(cmd)) {
                let (numbered, rest) = match rest.strip_prefix('*') {
                    Some(r) => (false, r),
                    None => (true, rest),
                };
                if let Some((title, end)) = group(rest, 0) {
                    let text = self.inline(title);
                    let after = rest[end..].trim();
                    let numbered = numbered && level <= 3;
                    self.blocks.push(Block::Heading { level, numbered, appendix: self.appendix, label: None, text });
                    if !after.is_empty() {
                        let text = self.inline(after);
                        self.blocks.push(Block::Para(text)); // \paragraph{Title} text
                    }
                    return;
                }
            }
        }
        if let Some(label) = command_arg(t, "label") {
            if let Some(Block::Heading { label: l @ None, .. }) = self.blocks.last_mut() {
                *l = Some(label.to_string());
            }
            return;
        }
        if let Some(key) = command_arg(t, "printwordcount") {
            self.blocks.push(Block::WordCount(key.to_string()));
            return;
        }
        // \newcommand{\tpTitle}{...}: a title-page field
        if let Some(rest) = t.strip_prefix("\\newcommand{\\").and_then(|r| r.strip_prefix(self.setup.title_prefix)) {
            if let Some((name, rest)) = rest.split_once('}') {
                if let Some((value, _)) = group(rest, 0) {
                    self.fields.push((name.to_string(), value.to_string()));
                    return;
                }
            }
        }
        let bare = t.trim_start_matches('\\');
        let name: String = bare.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let only = t.starts_with('\\') && bare[name.len()..].trim().is_empty();
        match name.as_str() {
            n if n == self.setup.make_title && only => self.blocks.push(Block::TitlePage(std::mem::take(&mut self.fields))),
            "clearpage" | "newpage" | "cleardoublepage" if only => self.blocks.push(Block::PageBreak),
            "tableofcontents" if only => self.blocks.push(Block::Contents),
            "listoffigures" if only => self.blocks.push(Block::ListOfFigures),
            "listoftables" if only => self.blocks.push(Block::ListOfTables),
            "printreferences" | "printbibliography" => self.blocks.push(Block::References),
            "printterms" | "printglossary" | "printglossaries" => self.blocks.push(Block::Terms),
            "startappendices" | "appendix" if only => self.appendix = true,
            "pagenumbering" => {
                if t.contains("{arabic}") {
                    self.blocks.push(Block::BodyStarts);
                }
            }
            // layout and PDF-only commands, which have no place in Word
            "FloatBarrier" | "begingroup" | "endgroup" | "hypersetup" | "pdfbookmark" | "startwordcount" | "stopwordcount"
            | "phantomsection" | "addcontentsline" | "noindent" | "centering" | "vspace" | "smallskip" | "medskip"
            | "bigskip" | "needspace" | "thispagestyle" | "pagestyle"
                if !t.contains(' ') || name == "phantomsection" || name == "vspace" || name == "pdfbookmark" => {}
            _ => {
                let text = self.inline(t);
                if !text.is_empty() {
                    self.blocks.push(Block::Para(text));
                }
            }
        }
    }

    /// `\item[label] text`, in the innermost open list.
    fn item(&mut self, rest: &str, lists: &mut [(bool, bool)]) {
        let Some((ordered, first)) = lists.last_mut() else {
            self.warn.push("\\item outside a list: read as a paragraph".into());
            let text = self.inline(rest.trim());
            self.blocks.push(Block::Para(text));
            return;
        };
        let (ordered, start) = (*ordered, std::mem::replace(first, false));
        let (label, rest) = match bracket(rest, 0) {
            Some((l, end)) => (Some(self.inline(l)), &rest[end..]),
            None => (None, rest),
        };
        let text = self.inline(rest.trim());
        let depth = (lists.len() - 1) as u8;
        self.blocks.push(Block::Item { ordered, depth, start, label, text });
    }

    /// A figure or a table: its caption and label, and a table's rows.
    fn float(&mut self, figure: bool, body: &[String]) {
        let (caption, label) = self.caption_label(body);
        if figure {
            let picture = self.picture(body, label.clone());
            self.blocks.push(Block::Figure { label, caption, picture });
            return;
        }
        let mut rows = Vec::new();
        let mut header = 0;
        let mut inside = false;
        let mut row = String::new();
        let (mut align, mut size, mut wide) = (Vec::new(), None, false);
        for l in body {
            let t = l.trim();
            if let Some(cmd) = ["tiny", "scriptsize", "footnotesize", "small", "normalsize", "large"].iter().find(|c| t == format!("\\{c}")) {
                size = Some(cmd.to_string());
                continue;
            }
            if t.starts_with("\\begin{tabular") {
                inside = true;
                wide = t.starts_with("\\begin{tabularx");
                // the column specification is the last argument: \begin{tabular}{spec}, \begin{tabularx}{width}{spec}
                let mut at = t.find('}').map_or(t.len(), |e| e + 1);
                let mut spec = "";
                while let Some((g, end)) = group(t, at) {
                    spec = g;
                    at = end;
                }
                align = columns(spec);
                continue;
            }
            if t.starts_with("\\end{tabular") {
                break;
            }
            if !inside || t.starts_with("\\toprule") || t.starts_with("\\bottomrule") {
                continue;
            }
            if t.starts_with("\\midrule") {
                header = rows.len();
                continue;
            }
            row.push_str(t);
            row.push(' ');
            if let Some(r) = row.trim_end().strip_suffix("\\\\") {
                let cells: Vec<Vec<Inline>> = split_cells(r).into_iter().map(|c| self.inline(c.trim())).collect();
                rows.push(cells);
                row.clear();
            }
        }
        self.blocks.push(Block::Table { label, caption, rows, header, align, size, wide });
    }

    /// A figure's picture: its TikZ source or its \includegraphics file, numbered within its chapter.
    fn picture(&mut self, body: &[String], label: Option<String>) -> Option<Picture> {
        const END: &str = "\\end{tikzpicture}";
        let all = body.join("\n");
        let tikz = all.find("\\begin{tikzpicture}").and_then(|a| all.rfind(END).map(|b| all[a..b + END.len()].to_string()));
        let graphics = all.find("\\includegraphics").and_then(|p| {
            let at = p + "\\includegraphics".len();
            let at = bracket(&all, at).map_or(at, |(_, e)| e);
            group(&all, at).map(|(f, _)| f.to_string())
        });
        if tikz.is_none() && graphics.is_none() {
            return None;
        }
        let (file, index) = match self.files.last_mut() {
            Some((f, n)) => {
                *n += 1;
                (f.clone(), *n - 1)
            }
            None => (String::new(), 0),
        };
        Some(Picture { file, index, label, tikz, graphics })
    }

    fn caption_label(&mut self, body: &[String]) -> (Vec<Inline>, Option<String>) {
        let all = body.join("\n");
        let caption = all.find("\\caption").and_then(|p| {
            let at = p + "\\caption".len();
            let at = bracket(&all, at).map_or(at, |(_, e)| e); // \caption[short]{long}
            group(&all, at).map(|(c, _)| c.to_string())
        });
        let label = all.find("\\label{").and_then(|p| group(&all, p + 6).map(|(l, _)| l.to_string()));
        let caption = caption.map(|c| self.inline(&c)).unwrap_or_default();
        (caption, label)
    }

    fn display(&mut self, env: &str, body: &[String]) {
        let mut label = None;
        let mut tex = Vec::new();
        for l in body {
            let mut t = l.trim().to_string();
            if let Some(p) = t.find("\\label{") {
                if let Some((lab, end)) = group(&t, p + 6) {
                    label = Some(lab.to_string());
                    t = format!("{}{}", &t[..p], &t[end..]).trim().to_string();
                }
            }
            if !t.is_empty() {
                tex.push(t);
            }
        }
        let tex = tex.join("\n");
        let tex = if env.starts_with("equation") { tex } else { format!("\\begin{{{env}}}{tex}\\end{{{env}}}") };
        let label = label.filter(|_| !env.ends_with('*'));
        self.blocks.push(Block::Display { tex, label });
    }

    /// The text of a line or an argument.
    pub fn inline(&mut self, s: &str) -> Vec<Inline> {
        let mut p = Inlines { r: self, out: Vec::new(), text: String::new() };
        p.run(s);
        p.flush();
        // a group's text joins the text around it: "A {word}" is one Text
        let mut out: Vec<Inline> = Vec::with_capacity(p.out.len());
        for i in p.out {
            match (out.last_mut(), i) {
                (Some(Inline::Text(a)), Inline::Text(b)) => a.push_str(&b),
                (_, i) => out.push(i),
            }
        }
        out
    }
}

/// The body of the environment opened on the line before `from`, up to its `\end` (nested ones of the same name
/// included), and the index of the line after the `\end`.
fn environment(lines: &[String], from: usize, env: &str) -> (Vec<String>, usize) {
    let (open, close) = (format!("\\begin{{{env}}}"), format!("\\end{{{env}}}"));
    let mut depth = 1;
    let mut body = Vec::new();
    let mut k = from;
    while k < lines.len() {
        let l = &lines[k];
        k += 1;
        depth += l.matches(&open).count();
        if l.contains(&close) {
            depth -= l.matches(&close).count();
            if depth == 0 {
                let before = l.split(&close).next().unwrap_or("");
                if !before.trim().is_empty() {
                    body.push(before.to_string());
                }
                break;
            }
        }
        body.push(l.clone());
    }
    (body, k)
}

/// The alignment of each column of a tabular specification: `l`, `c`, `r`; a paragraph column (`p{...}`, `X`, a
/// column type of the preamble such as `Y` or `P{...}`) is left-aligned. `@{...}`, `>{...}`, `<{...}` and `|` set no
/// column.
fn columns(spec: &str) -> Vec<char> {
    let b = spec.as_bytes();
    let mut out = Vec::new();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'@' | b'>' | b'<' | b'!' => {
                k = group(spec, k + 1).map_or(k + 1, |(_, e)| e);
                continue;
            }
            b'l' => out.push('l'),
            b'c' => out.push('c'),
            b'r' => out.push('r'),
            b'|' | b' ' | b'{' | b'}' => {}
            c if c.is_ascii_alphabetic() => {
                out.push('l');
                // an argument (p{3cm}, P{4cm}) belongs to its column
                if let Some((_, e)) = group(spec, k + 1) {
                    k = e;
                    continue;
                }
            }
            _ => {}
        }
        k += 1;
    }
    out
}

/// A table row's cells: split at `&` outside braces and maths, not at `\&`.
fn split_cells(row: &str) -> Vec<&str> {
    let b = row.as_bytes();
    let (mut cells, mut from, mut depth, mut math, mut k) = (Vec::new(), 0, 0i32, false, 0);
    while k < b.len() {
        match b[k] {
            b'\\' => k += 1,
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'$' => math = !math,
            b'&' if depth == 0 && !math => {
                cells.push(&row[from..k]);
                from = k + 1;
            }
            _ => {}
        }
        k += 1;
    }
    cells.push(&row[from..]);
    cells
}

/// The inline reader: text is gathered in `text` and pushed as one Text before any other element.
struct Inlines<'r, 'a> {
    r: &'r mut Reader<'a>,
    out: Vec<Inline>,
    text: String,
}

impl Inlines<'_, '_> {
    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.out.push(Inline::Text(std::mem::take(&mut self.text)));
        }
    }

    fn push(&mut self, i: Inline) {
        self.flush();
        self.out.push(i);
    }

    fn sub(&mut self, s: &str) -> Vec<Inline> {
        self.r.inline(s)
    }

    fn run(&mut self, s: &str) {
        let b = s.as_bytes();
        let mut k = 0;
        while k < s.len() {
            let c = s[k..].chars().next().unwrap();
            match c {
                '\\' => k = self.command(s, k),
                '{' => match group(s, k) {
                    Some((inside, end)) => {
                        let inner = self.sub(inside);
                        self.flush();
                        self.out.extend(inner);
                        k = end;
                    }
                    None => k += 1,
                },
                '}' => k += 1,
                '$' => {
                    let display = b.get(k + 1) == Some(&b'$');
                    let open = if display { 2 } else { 1 };
                    match find_unescaped(s, k + open, if display { "$$" } else { "$" }) {
                        Some(end) => {
                            self.push(Inline::Math(s[k + open..end].trim().to_string()));
                            k = end + open;
                        }
                        None => {
                            self.text.push('$');
                            k += 1;
                        }
                    }
                }
                '~' => {
                    self.text.push('\u{a0}');
                    k += 1;
                }
                '`' => {
                    if s[k..].starts_with("``") {
                        self.text.push('\u{201c}');
                        k += 2;
                    } else {
                        self.text.push('\u{2018}');
                        k += 1;
                    }
                }
                '\'' => {
                    if s[k..].starts_with("''") {
                        self.text.push('\u{201d}');
                        k += 2;
                    } else {
                        self.text.push('\u{2019}');
                        k += 1;
                    }
                }
                '-' if s[k..].starts_with("---") => {
                    self.text.push('\u{2014}');
                    k += 3;
                }
                '-' if s[k..].starts_with("--") => {
                    self.text.push('\u{2013}');
                    k += 2;
                }
                _ => {
                    self.text.push(c);
                    k += c.len_utf8();
                }
            }
        }
    }

    /// The command at `k` (a backslash); returns the index after it and its arguments.
    fn command(&mut self, s: &str, k: usize) -> usize {
        let rest = &s[k + 1..];
        let Some(first) = rest.chars().next() else { return k + 1 };
        if !first.is_ascii_alphabetic() {
            // \%, \&, \\, \, ...
            let after = k + 1 + first.len_utf8();
            match first {
                '\\' => self.push(Inline::Break),
                ',' => self.text.push('\u{202f}'),
                ' ' => self.text.push(' '),
                '-' | '@' | '/' => {}
                '(' => {
                    if let Some(end) = find_unescaped(s, after, "\\)") {
                        self.push(Inline::Math(s[after..end].trim().to_string()));
                        return end + 2;
                    }
                }
                _ => self.text.push(first),
            }
            return after;
        }
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let mut at = k + 1 + name.len();
        if s[at..].starts_with('*') {
            at += 1;
        }
        let arg = |at: usize| group(s, at);
        let skip_space = |at: usize| at + s[at..].len() - s[at..].trim_start_matches(' ').len();
        macro_rules! wrap {
            ($v:ident) => {{
                match arg(at) {
                    Some((x, end)) => {
                        let inner = self.sub(x);
                        self.push(Inline::$v(inner));
                        end
                    }
                    None => at,
                }
            }};
        }
        match name.as_str() {
            "textbf" => wrap!(Bold),
            "emph" | "textit" | "textsl" => wrap!(Italic),
            "texttt" => wrap!(Mono),
            "footnote" => wrap!(Note),
            "textrm" | "textsf" | "textup" | "textmd" | "textnormal" | "textsc" | "mbox" | "text" | "underline" => match arg(at) {
                Some((x, end)) => {
                    let inner = self.sub(x);
                    self.flush();
                    self.out.extend(inner);
                    end
                }
                None => at,
            },
            "textcolor" | "colorbox" => match arg(at).and_then(|(_, e)| arg(e)) {
                Some((x, end)) => {
                    let inner = self.sub(x);
                    self.flush();
                    self.out.extend(inner);
                    end
                }
                None => at,
            },
            "href" => match arg(at).and_then(|(url, e)| arg(e).map(|(t, end)| (url, t, end))) {
                Some((url, t, end)) => {
                    let text = self.sub(t);
                    self.push(Inline::Link { url: url.replace("\\%", "%").replace("\\#", "#"), text });
                    end
                }
                None => at,
            },
            "url" => match arg(at) {
                Some((url, end)) => {
                    self.push(Inline::Link { url: url.to_string(), text: vec![Inline::Text(url.to_string())] });
                    end
                }
                None => at,
            },
            "ref" | "autoref" | "cref" | "Cref" | "eqref" => match arg(at) {
                Some((label, end)) => {
                    self.push(Inline::Ref { label: label.to_string(), eq: name == "eqref" });
                    end
                }
                None => at,
            },
            "label" | "hypertarget" | "index" | "pageref" | "phantomsection" | "wordcountoff" | "nobreak" | "noindent" => {
                if name == "pageref" {
                    self.r.warn.push("\\pageref: Word has no page numbers to print here, left out".into());
                }
                // the target of \hypertarget is dropped; its text (second argument) is kept
                let mut end = arg(at).map_or(at, |(_, e)| e);
                if name == "hypertarget" {
                    if let Some((t, e)) = arg(end) {
                        let inner = self.sub(t);
                        self.flush();
                        self.out.extend(inner);
                        end = e;
                    }
                }
                end
            }
            "hyperlink" => match arg(at).and_then(|(_, e)| arg(e)) {
                Some((t, end)) => {
                    let inner = self.sub(t);
                    self.flush();
                    self.out.extend(inner);
                    end
                }
                None => at,
            },
            "cite" | "Cite" | "citep" | "parencite" | "citet" | "Citet" | "textcite" | "Textcite" | "cites" => {
                let narrative = matches!(name.as_str(), "citet" | "Citet" | "textcite" | "Textcite");
                let (cite, end) = citation(s, at, name == "cites");
                let capital = matches!(name.as_str(), "Citet" | "Textcite");
                self.push(Inline::Cite(Cite { narrative, capital, ..cite }));
                end
            }
            "gls" | "Gls" | "glspl" | "Glspl" | "glstext" | "Glstext" | "acrshort" => match arg(at) {
                Some((key, end)) => {
                    let form = match name.as_str() {
                        "Gls" | "Glstext" => TermForm::Capital,
                        "glspl" => TermForm::Plural,
                        "Glspl" => TermForm::CapitalPlural,
                        _ => TermForm::Plain,
                    };
                    self.push(Inline::Term { key: key.to_string(), form });
                    end
                }
                None => at,
            },
            "glslink" => match arg(at).and_then(|(key, e)| arg(e).map(|(t, end)| (key, t, end))) {
                Some((key, t, end)) => {
                    let inner = self.sub(t);
                    self.push(Inline::Term { key: key.to_string(), form: TermForm::Text(inner) });
                    end
                }
                None => at,
            },
            "ldots" | "dots" | "textellipsis" => {
                self.text.push('\u{2026}');
                skip_space(at)
            }
            "textendash" => {
                self.text.push('\u{2013}');
                at
            }
            "textemdash" => {
                self.text.push('\u{2014}');
                at
            }
            "S" => {
                self.text.push('\u{a7}');
                skip_space(at)
            }
            "LaTeX" | "TeX" => {
                self.text.push_str(&name);
                at
            }
            "textasciitilde" => {
                self.text.push('~');
                at
            }
            "textbackslash" => {
                self.text.push('\\');
                at
            }
            _ => {
                // a labelled list's reference: \hypref{2a} -> H2a
                if let Some((_, _, prefix)) = self.r.setup.lists.iter().find(|(_, cmd, _)| *cmd == name) {
                    if let Some((n, end)) = arg(at) {
                        self.text.push_str(prefix);
                        self.text.push_str(n);
                        return end;
                    }
                }
                self.r.warn.push(format!("\\{name}: no rule for Word, its text kept"));
                match arg(at) {
                    Some((x, end)) => {
                        let inner = self.sub(x);
                        self.flush();
                        self.out.extend(inner);
                        end
                    }
                    None => skip_space(at),
                }
            }
        }
    }
}

/// The index of `pat` in `s` from `from`, not escaped by a backslash.
fn find_unescaped(s: &str, from: usize, pat: &str) -> Option<usize> {
    let mut k = from;
    while let Some(p) = s[k..].find(pat) {
        let at = k + p;
        let escaped = s[..at].chars().rev().take_while(|&c| c == '\\').count() % 2 == 1;
        if !escaped {
            return Some(at);
        }
        k = at + pat.len();
    }
    None
}

/// The arguments of a citation command from `at`: `[post]{keys}`, `[pre][post]{keys}`, or with `\cites` a run of
/// them, one per key group. Returns the citation and the index after it.
fn citation(s: &str, mut at: usize, multi: bool) -> (Cite, usize) {
    let mut items = Vec::new();
    loop {
        let mut opts = Vec::new();
        while let Some((o, end)) = bracket(s, at) {
            opts.push(tidy_note(o));
            at = end;
        }
        let Some((keys, end)) = group(s, at) else { break };
        at = end;
        let (pre, post) = match opts.len() {
            0 => (String::new(), String::new()),
            1 => (String::new(), opts.remove(0)),
            _ => (opts.remove(0), opts.remove(0)),
        };
        let keys: Vec<&str> = keys.split(',').map(str::trim).filter(|k| !k.is_empty()).collect();
        let n = keys.len();
        for (i, key) in keys.into_iter().enumerate() {
            // a prenote belongs to the first key, a postnote to the last, as biblatex prints them
            items.push(CiteItem {
                key: key.to_string(),
                pre: if i == 0 { pre.clone() } else { String::new() },
                post: if i + 1 == n { post.clone() } else { String::new() },
            });
        }
        if !multi || !(s[at..].starts_with('[') || s[at..].starts_with('{')) {
            break;
        }
    }
    (Cite { items, narrative: false, capital: false }, at)
}

/// A pre- or postnote as printed: `p.~27` is `p. 27`.
fn tidy_note(s: &str) -> String {
    s.replace('~', "\u{a0}").replace("--", "\u{2013}").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup<'static> {
        static LISTS: std::sync::OnceLock<Vec<(String, String, String)>> = std::sync::OnceLock::new();
        // the plugin's default labelled lists (`lists` in data.json: rq rqref RQ, hyp hypref H)
        let lists = LISTS.get_or_init(|| vec![("rq".into(), "rqref".into(), "RQ".into()), ("hyp".into(), "hypref".into(), "H".into())]);
        Setup { lists, title_prefix: "tp", make_title: "maketitlepage", listing_env: "handtyped", term: "term" }
    }

    fn read(main: &str, files: &[(&str, &str)]) -> (Vec<Block>, Vec<String>) {
        let files: Vec<(String, String)> = files.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        document(main, &|n| files.iter().find(|f| f.0 == n).map(|f| f.1.clone()), &setup())
    }

    fn t(s: &str) -> Inline {
        Inline::Text(s.into())
    }

    #[test]
    fn headings_labels_and_inputs() {
        let ch = "% Generated from x\n% !TEX root = main.tex\n\\startwordcount{intro}\n\\section{Introduction}\n\\label{sec:intro}\n\\printwordcount{intro}\n\n\\subsection{Aim and \\emph{scope}}\n\\label{sec:intro:aim}\n\nText with 5\\% and ``quotes''---here.\n\\stopwordcount\n";
        let main = "\\documentclass{article}\n\\input{0-preamble}\n\\begin{document}\n\\input{1-title_page}\n\\tableofcontents\n\\clearpage\n\\pagenumbering{arabic}\n\\input{3-introduction}\n\\input{4-left}\n\\end{document}\n";
        let title = "\\newcommand{\\tpTitle}{A Title}\n\\newcommand{\\tpAuthor}{A. Author}\n\\maketitlepage\n";
        let (b, w) = read(main, &[("1-title_page", title), ("3-introduction", ch), ("4-left", "\\endinput% left out\n\\section{Gone}\n")]);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(
            b,
            [
                Block::TitlePage(vec![("Title".into(), "A Title".into()), ("Author".into(), "A. Author".into())]),
                Block::Contents,
                Block::PageBreak,
                Block::BodyStarts,
                Block::Heading { level: 1, numbered: true, appendix: false, label: Some("sec:intro".into()), text: vec![t("Introduction")] },
                Block::WordCount("intro".into()),
                Block::Heading { level: 2, numbered: true, appendix: false, label: Some("sec:intro:aim".into()), text: vec![t("Aim and "), Inline::Italic(vec![t("scope")])] },
                Block::Para(vec![t("Text with 5% and \u{201c}quotes\u{201d}\u{2014}here.")]),
            ]
        );
    }

    #[test]
    fn citations_refs_and_maths() {
        let (b, _) = read("\\begin{document}\nAs @x \\cite{a, b} and \\citet[p.~4]{c}, see Section~\\ref{sec:x} and $x_1$.\n\\end{document}", &[]);
        let Block::Para(p) = &b[0] else { panic!("{b:?}") };
        assert_eq!(p[1], Inline::Cite(Cite { items: vec![CiteItem { key: "a".into(), pre: "".into(), post: "".into() }, CiteItem { key: "b".into(), pre: "".into(), post: "".into() }], narrative: false, capital: false }));
        assert_eq!(p[3], Inline::Cite(Cite { items: vec![CiteItem { key: "c".into(), pre: "".into(), post: "p.\u{a0}4".into() }], narrative: true, capital: false }));
        assert_eq!(p[4], t(", see Section\u{a0}"));
        assert_eq!(p[5], Inline::Ref { label: "sec:x".into(), eq: false });
        assert_eq!(p[7], Inline::Math("x_1".into()));
        let (b, _) = read("\\begin{document}\n\\cites[see][p.~2]{a}{b}\n\\end{document}", &[]);
        let Block::Para(p) = &b[0] else { panic!() };
        let Inline::Cite(c) = &p[0] else { panic!("{p:?}") };
        assert_eq!(c.items.iter().map(|i| (i.key.as_str(), i.pre.as_str(), i.post.as_str())).collect::<Vec<_>>(), [("a", "see", "p.\u{a0}2"), ("b", "", "")]);
        // a group the converter splits, each work in its own brackets (author, 2026-12-17): "[1, p. 14], [2, p. 3]."
        let (b, _) = read("\\begin{document}\nx \\cite[p.~14]{a}, \\cite[p.~3]{b}.\n\\end{document}", &[]);
        let Block::Para(p) = &b[0] else { panic!() };
        let cite = |key: &str, post: &str| Inline::Cite(Cite { items: vec![CiteItem { key: key.into(), pre: "".into(), post: post.into() }], narrative: false, capital: false });
        assert_eq!(p[1..], [cite("a", "p.\u{a0}14"), t(", "), cite("b", "p.\u{a0}3"), t(".")]);
    }

    #[test]
    fn lists_floats_and_displays() {
        let body = "\\begin{document}\n\\begin{enumerate}\n\\item \\textbf{One:} first\n\\begin{itemize}\n\\item inner\n\\end{itemize}\n\\item[\\textbf{H1}] \\hypertarget{hyp1}{}second\n\\end{enumerate}\n\
                    \\begin{figure}[htbp]\n\\centering\n\\resizebox{x}{!}{%\n\\begin{tikzpicture}\n\\end{tikzpicture}\n}\n\\caption{A picture \\cite{k}.}\n\\label{fig:p}\n\\end{figure}\n\
                    \\begin{table}[htbp]\n\\centering\n\\caption{Cells.}\n\\label{tab:c}\n\\small\n\\begin{tabular}{@{}lc@{}}\n\\toprule\nA & B \\\\\n\\midrule\n1 & 2\\% \\\\\n\\bottomrule\n\\end{tabular}\n\\end{table}\n\
                    \\[\nx = 1\n\\]\n\\begin{equation}\nC = 2\n  \\label{eq:c}\n\\end{equation}\n\\end{document}";
        let (b, w) = read(body, &[]);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(b[0], Block::Item { ordered: true, depth: 0, start: true, label: None, text: vec![Inline::Bold(vec![t("One:")]), t(" first")] });
        assert_eq!(b[1], Block::Item { ordered: false, depth: 1, start: true, label: None, text: vec![t("inner")] });
        assert_eq!(b[2], Block::Item { ordered: true, depth: 0, start: false, label: Some(vec![Inline::Bold(vec![t("H1")])]), text: vec![t("second")] });
        let Block::Figure { label, caption, picture } = &b[3] else { panic!("{:?}", b[3]) };
        assert_eq!((label.as_deref(), caption.len()), (Some("fig:p"), 3));
        let p = picture.as_ref().unwrap();
        assert_eq!((p.tikz.as_deref(), p.graphics.as_deref(), p.index), (Some("\\begin{tikzpicture}\n\\end{tikzpicture}"), None, 0));
        assert_eq!(
            b[4],
            Block::Table {
                label: Some("tab:c".into()),
                caption: vec![t("Cells.")],
                rows: vec![vec![vec![t("A")], vec![t("B")]], vec![vec![t("1")], vec![t("2%")]]],
                header: 1,
                align: vec!['l', 'c'],
                size: Some("small".into()),
                wide: false
            }
        );
        assert_eq!(columns("@{}lYYYrYY@{}"), ['l', 'l', 'l', 'l', 'r', 'l', 'l']);
        assert_eq!(columns(">{\\raggedright}p{3cm}|c|P{4cm}r"), ['l', 'c', 'l', 'r']);
        assert_eq!(b[5], Block::Display { tex: "x = 1".into(), label: None });
        assert_eq!(b[6], Block::Display { tex: "C = 2".into(), label: Some("eq:c".into()) });
    }

    #[test]
    fn appendices_and_document_commands() {
        let (b, _) = read("\\begin{document}\n\\section*{Glossary}\n\\phantomsection\\addcontentsline{toc}{section}{Glossary}\n\\printterms\n\\printreferences\n\\startappendices\n\\subsection{Power}\n\\label{app:power}\n\\end{document}", &[]);
        assert_eq!(b[0], Block::Heading { level: 1, numbered: false, appendix: false, label: None, text: vec![t("Glossary")] });
        assert_eq!(b[1..3], [Block::Terms, Block::References]);
        assert_eq!(b[3], Block::Heading { level: 2, numbered: true, appendix: true, label: Some("app:power".into()), text: vec![t("Power")] });
    }

    #[test]
    fn glossary_entries_and_their_uses() {
        let main = "\\input{0-preamble}\n\\input{Terms}\n\\begin{document}\nThe \\gls{SNR}, \\Glspl{calibrationset} and \\glslink{AP}{average precision}.\n\\end{document}";
        let terms = "% Generated\n\\term{SNR}{SNR}{Signal-to-Noise Ratio}{Signal against noise.}\n\\term[calibration set]{calibrationset}{Calibration Set}{}{Inputs, see \\gls{SNR}.}\n";
        let files = [("Terms", terms)];
        let t = terms_of(main, &files);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].key.as_str(), &t[0].text, &t[0].long), ("SNR", &vec![self::t("SNR")], &vec![self::t("Signal-to-Noise Ratio")]));
        assert_eq!(t[1].text, vec![self::t("calibration set")]);
        let (b, _) = read(main, &files);
        let Block::Para(p) = &b[0] else { panic!("{b:?}") };
        assert_eq!(p[1], Inline::Term { key: "SNR".into(), form: TermForm::Plain });
        assert_eq!(p[3], Inline::Term { key: "calibrationset".into(), form: TermForm::CapitalPlural });
        assert_eq!(p[5], Inline::Term { key: "AP".into(), form: TermForm::Text(vec![self::t("average precision")]) });
    }

    fn terms_of(main: &str, files: &[(&str, &str)]) -> Vec<TermDef> {
        let files: Vec<(String, String)> = files.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        terms(main, &|n| files.iter().find(|f| f.0 == n).map(|f| f.1.clone()), &setup())
    }

    #[test]
    fn unknown_commands_keep_their_text_and_warn() {
        let (b, w) = read("\\begin{document}\nA \\mystery{word} and \\hypref{2a}.\n\\end{document}", &[]);
        assert_eq!(b[0], Block::Para(vec![t("A word and H2a.")]));
        assert_eq!(w, ["\\mystery: no rule for Word, its text kept"]);
    }
}
