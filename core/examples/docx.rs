//! Writes the Word document of an output folder outside Obsidian, as the plugin would (for trying the Word output on
//! a copy of a real document):
//!
//!     cargo run --release -p latex-core --example docx -- <output folder> <template.docx> <out.docx> [bib name]
//!
//! The folder holds main.tex, the chapters' .tex, the last build's main.aux and main.bbl, wordcounts.tex and the .bib
//! (default `My Library.bib`).

use std::{fs, path::Path, time::Instant};

use latex_core::convert::{parse_lists, DEFAULT_LISTS};
use latex_core::docx::{read::Setup, write, Sources};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: docx <output folder> <template.docx> <out.docx> [bib name]");
        std::process::exit(2);
    }
    let dir = Path::new(&a[1]);
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    let bib_name = a.get(4).map_or("My Library.bib", String::as_str);
    let (main, aux, bbl, bib, counts) = (read("main.tex"), read("main.aux"), read("main.bbl"), read(bib_name), read("wordcounts.tex"));
    let template = fs::read(&a[2]).expect("the template");
    let lists = parse_lists(DEFAULT_LISTS);
    let input = |name: &str| fs::read_to_string(dir.join(format!("{name}.tex"))).ok();
    let started = Instant::now();
    let sources = Sources {
        main: &main,
        input: &input,
        aux: &aux,
        bbl: &bbl,
        bib: &bib,
        counts: &counts,
        template: &template,
        setup: Setup { lists: &lists, title_prefix: "tp", make_title: "maketitlepage", listing_env: "handtyped" },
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
