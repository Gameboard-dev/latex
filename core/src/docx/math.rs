//! LaTeX maths as Office Math (OMML), Word's own equations, so that they stay editable in Word.
//!
//! The notes' maths is the LaTeX that MathJax draws in Obsidian and amsmath typesets in the PDF; this reads the part of
//! it a document uses (letters, numbers, operators, Greek, scripts, fractions, roots, accents, `\left...\right` and
//! `\bigl...\bigr` pairs, function names, `\text` and the font commands, large operators, and the matrix-like
//! environments: aligned, gathered, split, cases, the matrices and array) into a small tree, and writes the tree as
//! OMML. A command without a rule prints its name and is reported, so nothing disappears.
//!
//! A displayed formula wider than the space it has is broken, as `split` would break it by hand: before a `+` or `-`
//! at its top level, the continuation lines indented under the right-hand side of its first relation (author,
//! 2026-12-13: "long display equations that fit the page"). The width is estimated from the glyphs, in em.

#[derive(Clone, Debug, PartialEq)]
pub enum M {
    Run(String, Sty),
    Frac { num: Vec<M>, den: Vec<M>, bar: bool },
    Scripts { base: Box<M>, sub: Option<Vec<M>>, sup: Option<Vec<M>> },
    Delim { open: String, close: String, body: Vec<M> },
    Rad { deg: Option<Vec<M>>, body: Vec<M> },
    Acc { chr: char, body: Vec<M> },
    Bar(Vec<M>),
    Nary { chr: char, sub: Option<Vec<M>>, sup: Option<Vec<M>>, body: Vec<M> },
    Matrix { rows: Vec<Vec<Vec<M>>>, cols: Vec<char> },
    Group(Vec<M>),
}

/// How a run is set: italic letters (the default), upright, bold, bold italic, text, or a math alphabet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sty {
    Var,
    Upright,
    Bold,
    BoldItalic,
    Text,
    Script,
    DoubleStruck,
    Fraktur,
    Sans,
    Mono,
}

const BINARY: &str = "+\u{2212}\u{d7}\u{b7}\u{b1}\u{2213}\u{2217}\u{2218}\u{22c5}\u{f7}\u{222a}\u{2229}\u{2227}\u{2228}\u{2295}\u{2297}";
const RELATION: &str = "=<>\u{2264}\u{2265}\u{2260}\u{2248}\u{223c}\u{2243}\u{2261}\u{2208}\u{2209}\u{2282}\u{2286}\u{2283}\u{2287}\u{2192}\u{2190}\u{2194}\u{21d2}\u{21d0}\u{21d4}\u{21a6}\u{221d}\u{226a}\u{226b}\u{2223}\u{2225}\u{22a5}";

fn greek(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "\u{3b1}",
        "beta" => "\u{3b2}",
        "gamma" => "\u{3b3}",
        "delta" => "\u{3b4}",
        "epsilon" => "\u{3f5}",
        "varepsilon" => "\u{3b5}",
        "zeta" => "\u{3b6}",
        "eta" => "\u{3b7}",
        "theta" => "\u{3b8}",
        "vartheta" => "\u{3d1}",
        "iota" => "\u{3b9}",
        "kappa" => "\u{3ba}",
        "lambda" => "\u{3bb}",
        "mu" => "\u{3bc}",
        "nu" => "\u{3bd}",
        "xi" => "\u{3be}",
        "pi" => "\u{3c0}",
        "varpi" => "\u{3d6}",
        "rho" => "\u{3c1}",
        "varrho" => "\u{3f1}",
        "sigma" => "\u{3c3}",
        "varsigma" => "\u{3c2}",
        "tau" => "\u{3c4}",
        "upsilon" => "\u{3c5}",
        "phi" => "\u{3d5}",
        "varphi" => "\u{3c6}",
        "chi" => "\u{3c7}",
        "psi" => "\u{3c8}",
        "omega" => "\u{3c9}",
        "Gamma" => "\u{393}",
        "Delta" => "\u{394}",
        "Theta" => "\u{398}",
        "Lambda" => "\u{39b}",
        "Xi" => "\u{39e}",
        "Pi" => "\u{3a0}",
        "Sigma" => "\u{3a3}",
        "Upsilon" => "\u{3a5}",
        "Phi" => "\u{3a6}",
        "Psi" => "\u{3a8}",
        "Omega" => "\u{3a9}",
        _ => return None,
    })
}

/// Symbols set upright: operators, relations, arrows, dots and the like.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "times" => "\u{d7}",
        "cdot" => "\u{22c5}",
        "pm" => "\u{b1}",
        "mp" => "\u{2213}",
        "div" => "\u{f7}",
        "ast" => "\u{2217}",
        "star" => "\u{22c6}",
        "circ" => "\u{2218}",
        "bullet" => "\u{2219}",
        "oplus" => "\u{2295}",
        "otimes" => "\u{2297}",
        "cup" => "\u{222a}",
        "cap" => "\u{2229}",
        "wedge" | "land" => "\u{2227}",
        "vee" | "lor" => "\u{2228}",
        "setminus" => "\u{2216}",
        "le" | "leq" => "\u{2264}",
        "ge" | "geq" => "\u{2265}",
        "ne" | "neq" => "\u{2260}",
        "approx" => "\u{2248}",
        "sim" => "\u{223c}",
        "simeq" => "\u{2243}",
        "equiv" => "\u{2261}",
        "propto" => "\u{221d}",
        "ll" => "\u{226a}",
        "gg" => "\u{226b}",
        "in" => "\u{2208}",
        "notin" => "\u{2209}",
        "ni" => "\u{220b}",
        "subset" => "\u{2282}",
        "subseteq" => "\u{2286}",
        "supset" => "\u{2283}",
        "supseteq" => "\u{2287}",
        "to" | "rightarrow" => "\u{2192}",
        "leftarrow" | "gets" => "\u{2190}",
        "leftrightarrow" => "\u{2194}",
        "Rightarrow" | "implies" => "\u{21d2}",
        "Leftarrow" => "\u{21d0}",
        "Leftrightarrow" | "iff" => "\u{21d4}",
        "mapsto" => "\u{21a6}",
        "mid" => "\u{2223}",
        "parallel" => "\u{2225}",
        "perp" => "\u{22a5}",
        "top" => "\u{22a4}",
        "bot" => "\u{22a5}",
        "infty" => "\u{221e}",
        "partial" => "\u{2202}",
        "nabla" => "\u{2207}",
        "forall" => "\u{2200}",
        "exists" => "\u{2203}",
        "neg" | "lnot" => "\u{ac}",
        "emptyset" | "varnothing" => "\u{2205}",
        "ell" => "\u{2113}",
        "hbar" => "\u{210f}",
        "prime" => "\u{2032}",
        "angle" => "\u{2220}",
        "deg" => "\u{b0}",
        "ldots" | "dots" | "dotsc" => "\u{2026}",
        "cdots" | "dotsb" => "\u{22ef}",
        "vdots" => "\u{22ee}",
        "ddots" => "\u{22f1}",
        "colon" => ":",
        "langle" => "\u{27e8}",
        "rangle" => "\u{27e9}",
        "lvert" | "rvert" | "vert" => "|",
        "lVert" | "rVert" | "Vert" => "\u{2016}",
        "lfloor" => "\u{230a}",
        "rfloor" => "\u{230b}",
        "lceil" => "\u{2308}",
        "rceil" => "\u{2309}",
        "quad" => "\u{2003}",
        "qquad" => "\u{2003}\u{2003}",
        "percent" => "%",
        _ => return None,
    })
}

const FUNCTIONS: [&str; 33] = [
    "log", "ln", "lg", "exp", "sin", "cos", "tan", "sec", "csc", "cot", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "max", "min",
    "sup", "inf", "lim", "liminf", "limsup", "det", "dim", "ker", "gcd", "hom", "arg", "Pr", "argmax", "argmin", "mod",
];

fn nary(name: &str) -> Option<char> {
    Some(match name {
        "sum" => '\u{2211}',
        "prod" => '\u{220f}',
        "coprod" => '\u{2210}',
        "int" => '\u{222b}',
        "iint" => '\u{222c}',
        "iiint" => '\u{222d}',
        "oint" => '\u{222e}',
        "bigcup" => '\u{22c3}',
        "bigcap" => '\u{22c2}',
        "bigoplus" => '\u{2a01}',
        "bigotimes" => '\u{2a02}',
        _ => return None,
    })
}

fn accent(name: &str) -> Option<char> {
    Some(match name {
        "hat" | "widehat" => '\u{302}',
        "tilde" | "widetilde" => '\u{303}',
        "bar" => '\u{304}',
        "dot" => '\u{307}',
        "ddot" => '\u{308}',
        "vec" => '\u{20d7}',
        "check" => '\u{30c}',
        "breve" => '\u{306}',
        "acute" => '\u{301}',
        "grave" => '\u{300}',
        _ => return None,
    })
}

fn font(name: &str) -> Option<Sty> {
    Some(match name {
        "mathbf" => Sty::Bold,
        "boldsymbol" | "bm" => Sty::BoldItalic,
        "mathrm" | "mathup" => Sty::Upright,
        "mathit" => Sty::Var,
        "mathcal" | "mathscr" => Sty::Script,
        "mathbb" => Sty::DoubleStruck,
        "mathfrak" => Sty::Fraktur,
        "mathsf" => Sty::Sans,
        "mathtt" => Sty::Mono,
        _ => return None,
    })
}

const BIG: [&str; 16] = ["bigl", "bigr", "Bigl", "Bigr", "biggl", "biggr", "Biggl", "Biggr", "big", "Big", "bigg", "Bigg", "bigm", "Bigm", "biggm", "Biggm"];

struct Parser {
    s: Vec<char>,
    k: usize,
    warn: Vec<String>,
}

/// The tree of a formula, and what had no rule.
pub fn parse(tex: &str) -> (Vec<M>, Vec<String>) {
    let mut p = Parser { s: tex.chars().collect(), k: 0, warn: Vec::new() };
    let mut out = Vec::new();
    while p.k < p.s.len() {
        let before = p.k;
        out.extend(p.list(false));
        if p.k == before {
            p.k += 1; // a stray } or & at the top
        } else if p.peek() == Some('}') {
            p.k += 1;
        }
    }
    (out, p.warn)
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.s.get(self.k).copied()
    }

    fn rest_starts(&self, t: &str) -> bool {
        t.chars().enumerate().all(|(i, c)| self.s.get(self.k + i) == Some(&c))
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.k += 1;
        }
    }

    /// The name of the command at k (after the backslash), without moving.
    fn command_name(&self) -> String {
        self.s[self.k + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect()
    }

    /// Elements up to a `}`, the end, `\right`, `\end`, a closing `\bigr`, or, inside an environment, `&` and `\\`.
    fn list(&mut self, in_env: bool) -> Vec<M> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            let Some(c) = self.peek() else { break };
            if c == '}' || (in_env && (c == '&' || self.rest_starts("\\\\"))) {
                break;
            }
            if c == '\\' {
                let n = self.command_name();
                if n == "right" || n == "end" || (BIG.contains(&n.as_str()) && n.ends_with('r')) {
                    break;
                }
            }
            self.atom(&mut out, in_env);
        }
        out
    }

    /// One argument: a `{...}` group's elements, or one token.
    fn arg(&mut self) -> Vec<M> {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.k += 1;
                let l = self.list(false);
                if self.peek() == Some('}') {
                    self.k += 1;
                }
                l
            }
            Some(_) => {
                let mut out = Vec::new();
                self.atom(&mut out, false);
                out
            }
            None => Vec::new(),
        }
    }

    /// A `{...}` argument as raw text (\text, \operatorname, environment names).
    fn raw_arg(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return self.peek().map(|c| {
                self.k += 1;
                c.to_string()
            }).unwrap_or_default();
        }
        let (mut depth, start) = (0, self.k);
        while let Some(c) = self.peek() {
            self.k += 1;
            match c {
                '\\' => self.k += 1,
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return self.s[start + 1..self.k - 1].iter().collect();
                    }
                }
                _ => {}
            }
        }
        self.s[start + 1..].iter().collect()
    }

    fn optional(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some('[') {
            return None;
        }
        let start = self.k + 1;
        while let Some(c) = self.peek() {
            self.k += 1;
            if c == ']' {
                return Some(self.s[start..self.k - 1].iter().collect());
            }
        }
        None
    }

    /// A delimiter after \left, \right or \bigl: its character ("" for `.`).
    fn delimiter(&mut self) -> String {
        self.skip_ws();
        match self.peek() {
            Some('\\') => {
                let n = self.command_name();
                if n.is_empty() {
                    let c = self.s.get(self.k + 1).copied().unwrap_or(' ');
                    self.k += 2;
                    return match c {
                        '{' => "{".into(),
                        '}' => "}".into(),
                        '|' => "\u{2016}".into(),
                        c => c.to_string(),
                    };
                }
                self.k += 1 + n.len();
                symbol(&n).unwrap_or("").to_string()
            }
            Some('.') => {
                self.k += 1;
                String::new()
            }
            Some(c) => {
                self.k += 1;
                c.to_string()
            }
            None => String::new(),
        }
    }

    /// One token into `out`, with any `^`, `_` or `'` after it applied to the last element.
    fn atom(&mut self, out: &mut Vec<M>, in_env: bool) {
        let c = self.peek().unwrap();
        match c {
            '{' => {
                let l = self.arg();
                out.push(group(l));
            }
            '^' | '_' => {
                self.k += 1;
                let script = self.arg();
                let base = out.pop().unwrap_or_else(|| M::Run(String::new(), Sty::Upright));
                out.push(attach(base, c == '_', script));
            }
            '\'' => {
                self.k += 1;
                let base = out.pop().unwrap_or_else(|| M::Run(String::new(), Sty::Upright));
                out.push(attach(base, false, vec![M::Run("\u{2032}".into(), Sty::Upright)]));
            }
            '~' => {
                self.k += 1;
                out.push(M::Run("\u{a0}".into(), Sty::Upright));
            }
            '\\' => self.command(out, in_env),
            c if c.is_ascii_digit() || (c == '.' && self.s.get(self.k + 1).is_some_and(char::is_ascii_digit)) => {
                let start = self.k;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.k += 1;
                }
                out.push(M::Run(self.s[start..self.k].iter().collect(), Sty::Upright));
            }
            c if c.is_alphabetic() => {
                self.k += 1;
                out.push(M::Run(c.to_string(), Sty::Var));
            }
            '-' => {
                self.k += 1;
                out.push(M::Run("\u{2212}".into(), Sty::Upright));
            }
            '*' => {
                self.k += 1;
                out.push(M::Run("\u{2217}".into(), Sty::Upright));
            }
            '&' => {
                // an alignment point outside an environment: nothing to align to
                self.k += 1;
            }
            c => {
                self.k += 1;
                out.push(M::Run(c.to_string(), Sty::Upright));
            }
        }
    }

    fn command(&mut self, out: &mut Vec<M>, in_env: bool) {
        let name = self.command_name();
        if name.is_empty() {
            let c = self.s.get(self.k + 1).copied().unwrap_or(' ');
            self.k += 2;
            let t = match c {
                ',' => "\u{2009}",
                ';' => "\u{2005}",
                ':' | '>' => "\u{205f}",
                ' ' => " ",
                '!' | '/' => "",
                '{' => "{",
                '}' => "}",
                '|' => "\u{2016}",
                '\\' => "", // a line break outside an environment
                '%' => "%",
                '#' => "#",
                '&' => "&",
                '_' => "_",
                '$' => "$",
                _ => "",
            };
            if !t.is_empty() {
                out.push(M::Run(t.into(), Sty::Upright));
            }
            return;
        }
        self.k += 1 + name.len();
        let n = name.as_str();
        if let Some(g) = greek(n) {
            // lower-case Greek italic as TeX sets it, capitals upright
            let sty = if n.chars().next().unwrap().is_uppercase() { Sty::Upright } else { Sty::Var };
            out.push(M::Run(g.into(), sty));
        } else if let Some(s) = symbol(n) {
            out.push(M::Run(s.into(), Sty::Upright));
        } else if FUNCTIONS.contains(&n) {
            out.push(M::Run(n.into(), Sty::Upright));
        } else if let Some(chr) = nary(n) {
            let (mut sub, mut sup) = (None, None);
            loop {
                self.skip_ws();
                if self.rest_starts("\\limits") || self.rest_starts("\\nolimits") {
                    self.k += if self.rest_starts("\\limits") { 7 } else { 9 };
                } else if self.peek() == Some('_') {
                    self.k += 1;
                    sub = Some(self.arg());
                } else if self.peek() == Some('^') {
                    self.k += 1;
                    sup = Some(self.arg());
                } else {
                    break;
                }
            }
            let mut body = Vec::new();
            self.skip_ws();
            if self.peek().is_some_and(|c| c != '}' && c != '&') && !self.rest_starts("\\right") && !self.rest_starts("\\end") {
                self.atom(&mut body, in_env);
            }
            out.push(M::Nary { chr, sub, sup, body });
        } else if let Some(sty) = font(n) {
            let l = self.arg();
            out.push(group(restyle(l, sty)));
        } else if let Some(chr) = accent(n) {
            let body = self.arg();
            out.push(M::Acc { chr, body });
        } else {
            match n {
                "frac" | "dfrac" | "tfrac" | "cfrac" => {
                    let (num, den) = (self.arg(), self.arg());
                    out.push(M::Frac { num, den, bar: true });
                }
                "binom" | "dbinom" | "tbinom" => {
                    let (num, den) = (self.arg(), self.arg());
                    out.push(M::Delim { open: "(".into(), close: ")".into(), body: vec![M::Frac { num, den, bar: false }] });
                }
                "sqrt" => {
                    let deg = self.optional().map(|d| parse(&d).0);
                    let body = self.arg();
                    out.push(M::Rad { deg, body });
                }
                "overline" => {
                    let body = self.arg();
                    out.push(M::Bar(body));
                }
                "operatorname" => {
                    let starred = self.peek() == Some('*');
                    if starred {
                        self.k += 1;
                    }
                    let t = self.raw_arg();
                    out.push(M::Run(t.replace("\\!", "").replace("\\,", "\u{2009}"), Sty::Upright));
                }
                "text" | "textrm" | "textup" | "textnormal" | "mbox" | "textit" | "textbf" => {
                    let t = self.raw_arg();
                    let t = t.replace("\\%", "%").replace("\\&", "&").replace('~', "\u{a0}").replace("\\,", "\u{2009}");
                    out.push(M::Run(t, Sty::Text));
                }
                "left" => {
                    let open = self.delimiter();
                    let body = self.list(false);
                    let close = if self.rest_starts("\\right") {
                        self.k += 6;
                        self.delimiter()
                    } else {
                        self.warn.push("\\left without \\right".into());
                        String::new()
                    };
                    out.push(M::Delim { open, close, body });
                }
                b if BIG.contains(&b) => {
                    let d = self.delimiter();
                    if b.ends_with('l') {
                        // \bigl( ... \bigr): the pair as one growing delimiter
                        let body = self.list(in_env);
                        let close = if self.peek() == Some('\\') && BIG.contains(&self.command_name().as_str()) {
                            let n = self.command_name();
                            self.k += 1 + n.len();
                            self.delimiter()
                        } else {
                            String::new()
                        };
                        out.push(M::Delim { open: d, close, body });
                    } else if !d.is_empty() {
                        out.push(M::Run(d, Sty::Upright));
                    }
                }
                "begin" => {
                    let env = self.raw_arg();
                    out.push(self.environment(&env));
                }
                "hspace" | "hspace*" => {
                    self.raw_arg();
                    out.push(M::Run("\u{2003}".into(), Sty::Upright));
                }
                // no output: labels, numbering, layout and style switches
                "label" | "tag" | "notag" | "nonumber" | "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "limits" | "nolimits" | "middle" => {
                    if matches!(n, "label" | "tag") {
                        self.raw_arg();
                    }
                }
                other => {
                    self.warn.push(format!("\\{other}: no rule for Word equations, printed as its name"));
                    out.push(M::Run(other.into(), Sty::Upright));
                }
            }
        }
    }

    /// An environment's rows of cells, up to its `\end{...}`.
    fn environment(&mut self, env: &str) -> M {
        let spec = if env == "array" || env == "alignedat" { self.raw_arg() } else { String::new() };
        let mut rows: Vec<Vec<Vec<M>>> = Vec::new();
        let mut row: Vec<Vec<M>> = Vec::new();
        loop {
            let cell = self.list(true);
            row.push(cell);
            self.skip_ws();
            if self.peek() == Some('&') {
                self.k += 1;
            } else if self.rest_starts("\\\\") {
                self.k += 2;
                self.optional(); // \\[2pt]
                rows.push(std::mem::take(&mut row));
            } else if self.rest_starts("\\end") {
                self.k += 4;
                self.raw_arg();
                break;
            } else if self.peek() == Some('}') {
                self.k += 1;
            } else if self.peek().is_none() {
                break;
            }
        }
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(1);
        let base = env.trim_end_matches('*');
        let cols: Vec<char> = match base {
            "aligned" | "align" | "split" | "alignedat" | "alignat" | "flalign" | "eqnarray" => (0..width).map(|i| if i % 2 == 0 { 'r' } else { 'l' }).collect(),
            "cases" | "dcases" => vec!['l'; width],
            "array" => {
                let c: Vec<char> = spec.chars().filter(|c| matches!(c, 'l' | 'c' | 'r')).collect();
                (0..width).map(|i| c.get(i).copied().unwrap_or('c')).collect()
            }
            _ => vec!['c'; width],
        };
        // a pair of columns after the first (the `&&` of aligned) starts a quad away, as amsmath sets it
        if matches!(base, "aligned" | "align" | "alignedat" | "alignat" | "flalign") {
            for r in rows.iter_mut() {
                for (i, cell) in r.iter_mut().enumerate() {
                    if i >= 2 && i % 2 == 0 {
                        cell.insert(0, M::Run("\u{2003}\u{2003}".into(), Sty::Text));
                    }
                }
            }
        }
        let m = M::Matrix { rows, cols };
        match base {
            "cases" | "dcases" => M::Delim { open: "{".into(), close: String::new(), body: vec![m] },
            "pmatrix" => M::Delim { open: "(".into(), close: ")".into(), body: vec![m] },
            "bmatrix" => M::Delim { open: "[".into(), close: "]".into(), body: vec![m] },
            "Bmatrix" => M::Delim { open: "{".into(), close: "}".into(), body: vec![m] },
            "vmatrix" => M::Delim { open: "|".into(), close: "|".into(), body: vec![m] },
            "Vmatrix" => M::Delim { open: "\u{2016}".into(), close: "\u{2016}".into(), body: vec![m] },
            _ => m,
        }
    }
}

fn group(mut l: Vec<M>) -> M {
    if l.len() == 1 {
        l.pop().unwrap()
    } else {
        M::Group(l)
    }
}

fn attach(base: M, sub: bool, script: Vec<M>) -> M {
    match base {
        M::Scripts { base, sub: s, sup: p } if (sub && s.is_none()) || (!sub && p.is_none()) => {
            if sub {
                M::Scripts { base, sub: Some(script), sup: p }
            } else {
                M::Scripts { base, sub: s, sup: Some(script) }
            }
        }
        M::Nary { chr, sub: s, sup: p, body } if body.is_empty() => {
            if sub {
                M::Nary { chr, sub: Some(script), sup: p, body }
            } else {
                M::Nary { chr, sub: s, sup: Some(script), body }
            }
        }
        base => {
            let (sub, sup) = if sub { (Some(script), None) } else { (None, Some(script)) };
            M::Scripts { base: Box::new(base), sub, sup }
        }
    }
}

/// A font command over its argument: letters take the alphabet; bold also makes the rest bold.
fn restyle(l: Vec<M>, sty: Sty) -> Vec<M> {
    l.into_iter()
        .map(|m| match m {
            M::Run(t, old) => {
                let letter = t.chars().all(char::is_alphabetic);
                let new = match sty {
                    Sty::Bold => Sty::Bold,
                    Sty::BoldItalic if letter && old == Sty::Var => Sty::BoldItalic,
                    Sty::BoldItalic => Sty::Bold,
                    s if letter => s,
                    _ => old,
                };
                M::Run(t, new)
            }
            M::Group(v) => M::Group(restyle(v, sty)),
            M::Scripts { base, sub, sup } => M::Scripts { base: Box::new(restyle(vec![*base], sty).pop().unwrap()), sub, sup },
            other => other,
        })
        .collect()
}

// ------------------------------------------------------------------ width and breaking

/// The estimated width in em of elements at the text's size (scripts smaller).
pub fn width(l: &[M]) -> f32 {
    l.iter().map(width1).sum()
}

fn width1(m: &M) -> f32 {
    match m {
        M::Run(t, sty) => t
            .chars()
            .map(|c| match c {
                c if BINARY.contains(c) => 1.0,
                c if RELATION.contains(c) => 1.15,
                ',' | ';' | ':' | '.' | '!' => 0.35,
                '(' | ')' | '[' | ']' | '|' | '{' | '}' => 0.4,
                '\u{2003}' => 1.0,
                '\u{2009}' | '\u{2005}' | '\u{205f}' => 0.2,
                ' ' | '\u{a0}' => 0.3,
                c if c.is_uppercase() => 0.7,
                _ if *sty == Sty::Text => 0.5,
                _ => 0.55,
            })
            .sum(),
        M::Frac { num, den, .. } => width(num).max(width(den)) + 0.3,
        M::Scripts { base, sub, sup } => width1(base) + 0.7 * sub.as_deref().map_or(0.0, width).max(sup.as_deref().map_or(0.0, width)),
        M::Delim { body, .. } => width(body) + 0.8,
        M::Rad { deg, body } => width(body) + 1.0 + 0.5 * deg.as_deref().map_or(0.0, width),
        M::Acc { body, .. } | M::Bar(body) => width(body),
        M::Nary { sub, sup, body, .. } => 1.3 + 0.6 * sub.as_deref().map_or(0.0, width).max(sup.as_deref().map_or(0.0, width)) + width(body),
        M::Matrix { rows, cols } => (0..cols.len()).map(|c| rows.iter().map(|r| r.get(c).map_or(0.0, |x| width(x))).fold(0.0, f32::max)).sum::<f32>() + 0.5 * cols.len() as f32,
        M::Group(v) => width(v),
    }
}

fn is_op(m: &M, set: &str) -> bool {
    matches!(m, M::Run(t, _) if t.chars().count() == 1 && set.contains(t.as_str()))
}

/// A formula wider than `avail` em broken into lines, as a two-column matrix: the left side of its first top-level
/// relation in the first column, the right side broken before a top-level `+` or `-` into lines of the second column
/// (each continuation a quad in). A formula that fits, or has nowhere to break, is returned as it is.
pub fn fit(l: Vec<M>, avail: f32) -> Vec<M> {
    if width(&l) <= avail || l.len() == 1 && matches!(l[0], M::Matrix { .. }) {
        return l;
    }
    let rel = l.iter().position(|m| is_op(m, RELATION)).filter(|&p| p > 0);
    let (lhs, rhs): (Vec<M>, Vec<M>) = match rel {
        Some(p) => (l[..p].to_vec(), l[p..].to_vec()),
        None => (Vec::new(), l.clone()),
    };
    let room = (avail - width(&lhs)).max(avail * 0.4);
    let indent = 2.0;
    let mut lines: Vec<Vec<M>> = vec![Vec::new()];
    let mut last_break: Option<usize> = None; // index in the current line before which it may break
    for m in rhs {
        let limit = if lines.len() == 1 { room } else { room - indent };
        let line = lines.last_mut().unwrap();
        if is_op(&m, "+\u{2212}") && !line.is_empty() {
            last_break = Some(line.len());
        }
        line.push(m);
        if width(line) > limit {
            if let Some(b) = last_break.filter(|&b| b > 0) {
                let carry = line.split_off(b);
                lines.push(carry);
                last_break = None;
            }
        }
    }
    if lines.len() == 1 {
        return l; // nowhere to break
    }
    let rows: Vec<Vec<Vec<M>>> = lines
        .into_iter()
        .enumerate()
        .map(|(i, mut line)| {
            if i > 0 {
                line.insert(0, M::Run("\u{2003}\u{2003}".into(), Sty::Text));
            }
            vec![if i == 0 { lhs.clone() } else { Vec::new() }, line]
        })
        .collect();
    vec![M::Matrix { rows, cols: vec!['r', 'l'] }]
}

// ------------------------------------------------------------------ OMML

fn esc(s: &str) -> String {
    super::xml::esc(s)
}

pub fn omml(l: &[M]) -> String {
    l.iter().map(omml1).collect()
}

fn e(l: &[M]) -> String {
    format!("<m:e>{}</m:e>", omml(l))
}

/// A matrix cell. Word takes any cell as it is; LibreOffice, which turns Word equations into its own formula language,
/// shows an empty cell, or a cell that starts with a relation (`&=`), as an error mark (¿). An empty cell therefore
/// holds a space, and a relation at a cell's start has an invisible (zero-width) operand before it.
fn cell(c: &[M]) -> String {
    match c.first() {
        None => "<m:e><m:r><m:t xml:space=\"preserve\"> </m:t></m:r></m:e>".into(),
        Some(m) if is_op(m, RELATION) => format!("<m:e><m:r><m:t xml:space=\"preserve\">\u{200b}</m:t></m:r>{}</m:e>", omml(c)),
        Some(_) => e(c),
    }
}

fn omml1(m: &M) -> String {
    match m {
        M::Run(t, sty) => {
            let rpr = match sty {
                Sty::Var => String::new(),
                Sty::Upright => "<m:rPr><m:sty m:val=\"p\"/></m:rPr>".into(),
                Sty::Bold => "<m:rPr><m:sty m:val=\"b\"/></m:rPr>".into(),
                Sty::BoldItalic => "<m:rPr><m:sty m:val=\"bi\"/></m:rPr>".into(),
                Sty::Text => "<m:rPr><m:nor/></m:rPr>".into(),
                Sty::Script => "<m:rPr><m:scr m:val=\"script\"/><m:sty m:val=\"p\"/></m:rPr>".into(),
                Sty::DoubleStruck => "<m:rPr><m:scr m:val=\"double-struck\"/><m:sty m:val=\"p\"/></m:rPr>".into(),
                Sty::Fraktur => "<m:rPr><m:scr m:val=\"fraktur\"/><m:sty m:val=\"p\"/></m:rPr>".into(),
                Sty::Sans => "<m:rPr><m:scr m:val=\"sans-serif\"/><m:sty m:val=\"p\"/></m:rPr>".into(),
                Sty::Mono => "<m:rPr><m:scr m:val=\"monospace\"/><m:sty m:val=\"p\"/></m:rPr>".into(),
            };
            format!("<m:r>{rpr}<m:t xml:space=\"preserve\">{}</m:t></m:r>", esc(t))
        }
        M::Frac { num, den, bar } => {
            let pr = if *bar { String::new() } else { "<m:fPr><m:type m:val=\"noBar\"/></m:fPr>".into() };
            format!("<m:f>{pr}<m:num>{}</m:num><m:den>{}</m:den></m:f>", omml(num), omml(den))
        }
        M::Scripts { base, sub, sup } => {
            let b = e(std::slice::from_ref(base));
            match (sub, sup) {
                (Some(s), Some(p)) => format!("<m:sSubSup>{b}<m:sub>{}</m:sub><m:sup>{}</m:sup></m:sSubSup>", omml(s), omml(p)),
                (Some(s), None) => format!("<m:sSub>{b}<m:sub>{}</m:sub></m:sSub>", omml(s)),
                (None, Some(p)) => format!("<m:sSup>{b}<m:sup>{}</m:sup></m:sSup>", omml(p)),
                (None, None) => b,
            }
        }
        M::Delim { open, close, body } => format!(
            "<m:d><m:dPr><m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/></m:dPr>{}</m:d>",
            esc(open),
            esc(close),
            e(body)
        ),
        M::Rad { deg, body } => match deg {
            Some(d) => format!("<m:rad><m:deg>{}</m:deg>{}</m:rad>", omml(d), e(body)),
            None => format!("<m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/>{}</m:rad>", e(body)),
        },
        M::Acc { chr, body } => format!("<m:acc><m:accPr><m:chr m:val=\"{chr}\"/></m:accPr>{}</m:acc>", e(body)),
        M::Bar(body) => format!("<m:bar><m:barPr><m:pos m:val=\"top\"/></m:barPr>{}</m:bar>", e(body)),
        M::Nary { chr, sub, sup, body } => {
            let integral = matches!(chr, '\u{222b}'..='\u{222e}');
            let loc = if integral { "subSup" } else { "undOvr" };
            let mut pr = format!("<m:chr m:val=\"{chr}\"/><m:limLoc m:val=\"{loc}\"/>");
            if sub.is_none() {
                pr.push_str("<m:subHide m:val=\"1\"/>");
            }
            if sup.is_none() {
                pr.push_str("<m:supHide m:val=\"1\"/>");
            }
            format!(
                "<m:nary><m:naryPr>{pr}</m:naryPr><m:sub>{}</m:sub><m:sup>{}</m:sup>{}</m:nary>",
                sub.as_deref().map(omml).unwrap_or_default(),
                sup.as_deref().map(omml).unwrap_or_default(),
                e(body)
            )
        }
        M::Matrix { rows, cols } => {
            let mcs: String = cols
                .iter()
                .map(|c| {
                    let jc = match c {
                        'l' => "left",
                        'r' => "right",
                        _ => "center",
                    };
                    format!("<m:mc><m:mcPr><m:count m:val=\"1\"/><m:mcJc m:val=\"{jc}\"/></m:mcPr></m:mc>")
                })
                .collect();
            let body: String = rows
                .iter()
                .map(|r| {
                    let cells: String = (0..cols.len()).map(|i| cell(r.get(i).map_or(&[][..], |c| c.as_slice()))).collect();
                    format!("<m:mr>{cells}</m:mr>")
                })
                .collect();
            format!("<m:m><m:mPr><m:baseJc m:val=\"center\"/><m:plcHide m:val=\"1\"/><m:mcs>{mcs}</m:mcs></m:mPr>{body}</m:m>")
        }
        M::Group(v) => omml(v),
    }
}

/// A formula as plain characters, for where an equation cannot go (an entry of the list of figures): symbols as
/// themselves, a fraction as a/b, scripts after their base.
pub fn plain(tex: &str) -> String {
    fn flat(l: &[M]) -> String {
        l.iter()
            .map(|m| match m {
                M::Run(t, _) => t.clone(),
                M::Frac { num, den, .. } => format!("{}/{}", flat(num), flat(den)),
                M::Scripts { base, sub, sup } => {
                    format!("{}{}{}", flat(std::slice::from_ref(base)), sub.as_deref().map(flat).unwrap_or_default(), sup.as_deref().map(|s| format!("^{}", flat(s))).unwrap_or_default())
                }
                M::Delim { open, close, body } => format!("{open}{}{close}", flat(body)),
                M::Rad { body, .. } => format!("\u{221a}({})", flat(body)),
                M::Acc { body, .. } | M::Bar(body) | M::Group(body) => flat(body),
                M::Nary { chr, body, .. } => format!("{chr}{}", flat(body)),
                M::Matrix { rows, .. } => rows.iter().map(|r| r.iter().map(|c| flat(c)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("; "),
            })
            .collect()
    }
    flat(&parse(tex).0)
}

/// Inline maths: `<m:oMath>`.
pub fn inline(tex: &str, warn: &mut Vec<String>) -> String {
    let (l, w) = parse(tex);
    warn.extend(w.into_iter().map(|x| format!("${tex}$: {x}")));
    format!("<m:oMath>{}</m:oMath>", omml(&l))
}

/// Displayed maths, broken to fit `avail` em: `<m:oMathPara>`.
pub fn display(tex: &str, avail: f32, warn: &mut Vec<String>) -> String {
    let (l, w) = parse(tex);
    warn.extend(w.into_iter().map(|x| format!("displayed formula: {x}")));
    let l = fit(l, avail);
    format!("<m:oMathPara><m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr><m:oMath>{}</m:oMath></m:oMathPara>", omml(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &str, s: Sty) -> M {
        M::Run(t.into(), s)
    }

    #[test]
    fn scripts_fractions_and_functions() {
        let (l, w) = parse(r"C = \log_2\!\left(\frac{S_{\text{base}}}{S_{\text{model}}}\right)");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(l[0], run("C", Sty::Var));
        assert_eq!(l[1], run("=", Sty::Upright));
        assert_eq!(l[2], M::Scripts { base: Box::new(run("log", Sty::Upright)), sub: Some(vec![run("2", Sty::Upright)]), sup: None });
        let M::Delim { open, close, body } = &l[3] else { panic!("{:?}", l[3]) };
        assert_eq!((open.as_str(), close.as_str()), ("(", ")"));
        let M::Frac { num, .. } = &body[0] else { panic!() };
        assert_eq!(num[0], M::Scripts { base: Box::new(run("S", Sty::Var)), sub: Some(vec![run("base", Sty::Text)]), sup: None });
    }

    #[test]
    fn styles_greek_and_pairs() {
        let (l, w) = parse(r"\boldsymbol{\gamma}^\top \mathbf{s}_k + \operatorname{logit}\!\bigl(\Pr(y_{ij} = 1)\bigr) \in \{0, 1\}");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(l[0], M::Scripts { base: Box::new(run("\u{3b3}", Sty::BoldItalic)), sub: None, sup: Some(vec![run("\u{22a4}", Sty::Upright)]) });
        assert_eq!(l[1], M::Scripts { base: Box::new(run("s", Sty::Bold)), sub: Some(vec![run("k", Sty::Var)]), sup: None });
        assert_eq!(l[3], run("logit", Sty::Upright));
        assert!(matches!(&l[4], M::Delim { open, close, .. } if open == "(" && close == ")"));
        assert_eq!(&l[6..], [run("{", Sty::Upright), run("0", Sty::Upright), run(",", Sty::Upright), run("1", Sty::Upright), run("}", Sty::Upright)]);
    }

    #[test]
    fn aligned_rows_and_columns() {
        let (l, w) = parse(r"\begin{aligned} q &= x && \text{(encode)} \\ \tilde{r} &= S\,(q - Z) && \text{(decode)} \end{aligned}");
        assert!(w.is_empty(), "{w:?}");
        let M::Matrix { rows, cols } = &l[0] else { panic!("{l:?}") };
        assert_eq!(cols, &['r', 'l', 'r', 'l']);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][0], vec![M::Acc { chr: '\u{303}', body: vec![run("r", Sty::Var)] }]);
        // the && column carries the gap, the note follows it
        assert_eq!(rows[0][2], vec![run("\u{2003}\u{2003}", Sty::Text)]);
        assert_eq!(rows[0][3], vec![run("(encode)", Sty::Text)]);
    }

    #[test]
    fn unknown_commands_are_named_and_reported() {
        let (l, w) = parse(r"\foo x");
        assert_eq!(l, [run("foo", Sty::Upright), run("x", Sty::Var)]);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn long_formulas_break_before_a_top_level_plus() {
        let tex = r"y = \beta_0 + \beta_1 C_m + \beta_2 E_i + \beta_3 S_{ijk} + \beta_4 (C_m \times E_i) + u_{0i} + u_{1i} C_m + v_{0k} + w_j + r_m";
        let (l, _) = parse(tex);
        assert!(width(&l) > 20.0);
        let f = fit(l.clone(), 20.0);
        let M::Matrix { rows, cols } = &f[0] else { panic!("not broken: {f:?}") };
        assert_eq!(cols, &['r', 'l']);
        assert!(rows.len() >= 2);
        assert_eq!(rows[0][0], vec![run("y", Sty::Var)]);
        for r in &rows[1..] {
            assert!(r[0].is_empty());
            assert!(is_op(&r[1][1], "+\u{2212}"), "a continuation starts with its operator: {:?}", r[1]);
            assert!(width(&r[1]) <= 20.0 - width(&rows[0][0]) + 0.5, "a line is too wide");
        }
        // the parentheses are never split
        assert!(rows.iter().all(|r| r[1].iter().filter(|m| **m == run("(", Sty::Upright)).count() == r[1].iter().filter(|m| **m == run(")", Sty::Upright)).count()));
        assert_eq!(fit(l.clone(), 200.0), l, "a formula that fits is left alone");
    }

    #[test]
    fn omml_shapes() {
        let x = display(r"\frac{a}{b} + \sqrt{x} + \sum_{i=1}^{n} x_i", 100.0, &mut Vec::new());
        assert!(x.starts_with("<m:oMathPara>") && x.contains("<m:f><m:num>") && x.contains("<m:degHide") && x.contains("<m:chr m:val=\"\u{2211}\"/>"), "{x}");
        assert!(inline("x_1", &mut Vec::new()).contains("<m:sSub><m:e><m:r><m:t xml:space=\"preserve\">x</m:t></m:r></m:e><m:sub>"));
    }
}
