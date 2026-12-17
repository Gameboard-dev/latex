# The Word document

The plugin can write the document as a Word file (`<main>.docx` in the output folder) beside the PDF, from the same
output, by its own code: no pandoc or other program. Turn on **Also write a Word document** (it is written after each
successful full build), or run **Write the Word document** from the command palette or the notes folder's right-click
menu. It needs a LaTeX build first: the numbers come from it.

## How it is made

- **A module of its own.** The Word writer (`docx/`, crate `latex-docx`) is a second WebAssembly module inside
  main.js, compiled only when a Word document is first written, so its size (about 3.5 MB, mostly the bibliography's
  CSL processor) is not on every start. `core/src/word.rs` reads the files and makes the pictures, then hands them to
  it.
- **From the .tex, not the notes.** The chapters' `.tex` files in `main.tex`'s order are read back into a small
  document model (`docx/src/read.rs`). The notes therefore reach Word by the same conversion rules as they reach the
  PDF; there is one set of rules (convert.rs). `main.tex` decides what the document holds: a `\listoffigures` there is a
  list of figures in Word, and none without it.
- **LaTeX's numbers.** Section, appendix, figure, table and equation numbers are those of the last LaTeX build's
  `main.aux`; citation numbers follow its `main.bbl`; the cover's total word count comes from `wordcounts.tex`.
- **Contents and lists written out.** The contents, the list of figures and the list of tables are written with their
  entries already in them (from the same numbers and captions), each entry linked to its heading or caption, so the
  document opens complete and Word asks nothing. They carry no page numbers: pages are Word's own layout, which only
  Word can count, so any number written here could be wrong. In Word, Update Field (or printing with fields updated)
  adds them.
- **Citations.** The bibliography is formatted by [hayagriva](https://github.com/typst/hayagriva) with the official
  IEEE style of the Citation Style Language project (`docx/assets/csl/ieee.csl`, the file Zotero uses) and its en-US
  locale, both compiled in (CC BY-SA 3.0; attribution in THIRD-PARTY-LICENSES.txt). In the text a citation is printed
  as the PDF prints it: `[2, 7]`, `[8, p. 27]`, `Smith et al. [3]`, each number linked to its entry. A narrative
  citation's names are read from the .bib as biblatex reads them, so a name's prefix is printed only with `useprefix`
  (`van Dijk et al.`, `Van Dijk et al.` from `\Citet`), and `and others` is `et al.`.
- **Equations** (`docx/src/math.rs`) are Word's own (Office Math), converted from the LaTeX: letters, numbers,
  operators, Greek, scripts, fractions, roots, accents, `\left...\right` and `\bigl...\bigr` pairs, function names,
  `\text` and the font commands, large operators, and the aligned, gathered, split, cases, matrix and array
  environments. A command without a rule prints its name and is reported. A numbered equation sits in a borderless
  table of three columns, the equation centred and LaTeX's number at the right margin; a displayed formula wider than
  the text is broken before a `+` or `-` at its top level, its lines under the right-hand side of its first relation.
- **Tables** as booktabs sets them: rules above, below and under the header, each column aligned as its specification
  says, at the PDF's table size, across the line for `tabularx`.
- **Pictures.** A TikZ picture is the PDF LaTeX made of it (`tc/<chapter>-<n>.pdf`, with **Cache TikZ pictures** on
  and a full build), drawn as a 300 dpi PNG by Obsidian's own pdf.js; an `\includegraphics` file is taken as it is (PDF
  or PNG). Each is placed at the size LaTeX drew it, no wider than the text, with its caption as its description. A
  picture that cannot be made is left out, with the reason in the log.
- **The template.** With **Word template** set, the document is written into a copy of that `.docx` or `.dotx`: its
  styles, page setup, headers, footers and sections are kept, its sample text replaced. The title page, the front
  matter (up to `\pagenumbering{arabic}`) and the main body take its first, second and last section. Without one, the
  writer's own plain layout (A4, 2.54 cm margins, page numbers). Headings are numbered as LaTeX numbers them ("1",
  "1.1"); appendices keep LaTeX's letters. Over the template's styles: text aligned left, no coloured text, lines spaced
  1.5 unless the template sets its own spacing.

## Not yet

Code listings (a placeholder).

## Trying it outside Obsidian

```
cargo run --release -p latex-docx --example docx -- <output folder> <template.docx or -> <out.docx> [pictures folder]
```

The output folder must hold `main.tex`, the chapters' `.tex`, a build's `main.aux` and `main.bbl`, `wordcounts.tex`
and `My Library.bib`; the pictures folder each figure's picture as `<label>.png` at 300 dpi (`fig-design.png` for
`fig:design`). Warnings (what could not be represented) are printed.
