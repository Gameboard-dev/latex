//! Writes the Word document of an output folder outside Obsidian, as the plugin would (for trying the Word output on
//! a copy of a real document):
//!
//!     cargo run --release -p latex-docx --example docx -- <output folder> <template.docx or -> <out.docx> [pictures folder]
//!
//! The folder holds main.tex, the chapters' .tex, the last build's main.aux and main.bbl, wordcounts.tex and
//! `My Library.bib`. The pictures folder, if given, holds each figure's picture as `<label>.png` at 300 dpi, the
//! label's `:` written `-` (`fig-design.png`); in the plugin they come from LaTeX's own PDFs of the pictures.

use std::{fs, path::Path, time::Instant};

use latex_docx::{read::Picture, read::Setup, write, Image, Sources};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: docx <output folder> <template.docx or -> <out.docx> [pictures folder]");
        std::process::exit(2);
    }
    let dir = Path::new(&a[1]);
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    let (main, aux, bbl, bib, counts) = (read("main.tex"), read("main.aux"), read("main.bbl"), read("My Library.bib"), read("wordcounts.tex"));
    // "-": the module's own template
    let template = (a[2] != "-").then(|| fs::read(&a[2]).expect("the template"));
    let lists: Vec<(String, String, String)> = vec![("rq".into(), "rqref".into(), "RQ".into()), ("hyp".into(), "hypref".into(), "H".into())];
    let input = |name: &str| fs::read_to_string(dir.join(format!("{name}.tex"))).ok();
    let pictures_dir = a.get(4).map(Path::new);
    let pictures = |p: &Picture| {
        let file = pictures_dir?.join(format!("{}.png", p.label.as_deref()?.replace(':', "-")));
        Some(Image { png: fs::read(file).ok()?, dpi: 300.0 })
    };
    let started = Instant::now();
    let sources = Sources {
        main: &main,
        input: &input,
        aux: &aux,
        bbl: &bbl,
        bib: &bib,
        counts: &counts,
        template: template.as_deref(),
        setup: Setup { lists: &lists, title_prefix: "tp", make_title: "maketitlepage", listing_env: "handtyped", term: "term" },
        pictures: &pictures,
    };
    match write(&sources) {
        Ok(w) => {
            fs::write(&a[3], &w.bytes).expect("the .docx");
            eprintln!("wrote {} ({} KB) in {:?}", a[3], w.bytes.len() / 1024, started.elapsed());
            for x in w.warnings {
                eprintln!("  warning: {x}");
            }
        }
        Err(e) => {
            eprintln!("not written: {e}");
            std::process::exit(1);
        }
    }
}
