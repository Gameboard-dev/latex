# The Word document (in progress)

The plugin can write the document as a Word file (`.docx`) beside the PDF, from the same output, by its own code: no
pandoc or other program. This page records the design and what works so far. The setting that turns it on is not
there yet; until then it is tried with the example program (below).

## How it is made

- **From the .tex, not the notes.** The chapters' `.tex` files in `main.tex`'s order are read back into a small
  document model (`core/src/docx/read.rs`). The notes therefore reach Word by the same conversion rules as they reach
  the PDF; there is one set of rules (convert.rs).
- **LaTeX's numbers.** Section, appendix, figure, table and equation numbers are those of the last LaTeX build's
  `main.aux`; citation numbers follow its `main.bbl`; the cover's total word count comes from `wordcounts.tex`. A
  Word document written before any build prints `??` for references.
- **Citations.** The bibliography is formatted by [hayagriva](https://github.com/typst/hayagriva) with the official
  IEEE style of the Citation Style Language project (`core/assets/csl/ieee.csl`, the file Zotero uses) and its en-US
  locale, both compiled in (CC BY-SA 3.0; attribution in THIRD-PARTY-LICENSES.txt). In the text a citation is printed
  as the PDF prints it: `[2, 7]`, `[8, p. 27]`, `Smith et al. [3]`, each number linked to its entry, in the text's
  colour.
- **Equations** (`core/src/docx/math.rs`) are Word's own (Office Math), converted from the LaTeX: letters, numbers,
  operators, Greek, scripts, fractions, roots, accents, `\left...\right` and `\bigl...\bigr` pairs, function names,
  `\text` and the font commands, large operators, and the aligned, gathered, split, cases, matrix and array
  environments. A command without a rule prints its name and is reported. A numbered equation sits in a borderless
  table of three columns, the equation centred and LaTeX's number at the right margin, which every editor shows as
  meant (Word's own `#(n)` numbering does not show in LibreOffice or in Word before 2016). A displayed formula wider
  than the text is broken before a `+` or `-` at its top level, its lines under the right-hand side of its first
  relation, as `split` would set it by hand.
- **Pictures.** A figure's picture is given to the writer as a PNG with its resolution and placed at the size LaTeX
  drew it, no wider than the text, with its caption as its description. In the plugin the PNG will be made from the
  PDF that LaTeX made of the picture, by Obsidian's own pdf.js (no other program).
- **The template.** The document is written into a copy of a Word template (`.docx` or `.dotx`): its styles, page
  setup, headers, footers and sections are kept, and its sample text is replaced. The title page, the executive
  summary with the contents and lists, and the main body take the template's first, second and last section.
  Headings use its Heading 1 to 3, numbered as LaTeX numbers them ("1", "1.1"); appendices keep LaTeX's letters.
- **The brief's layout over the template** (to become settings): text aligned left, no coloured text, lines spaced
  1.5 unless the template sets its own spacing.

## What works

Title page (with the total word count), the table of contents and the lists of figures and tables (fields Word fills
on opening), headings with their numbers, paragraphs with bold, italic and code text, lists (labelled items keep their
labels), footnotes, web links, citations and the IEEE bibliography, cross-references printed as LaTeX's numbers and
linked, equations (inline and displayed, numbered, long ones broken), figures as pictures, tables (plain), captions
numbered with Word caption fields, page and section breaks.

## Not yet

Making the pictures in the plugin (pdf.js), code listings, the glossary's list, the setting and command.

## Trying it

```
cargo run --release -p latex-core --example docx -- <output folder> <template.docx> <out.docx> [pictures folder]
```

The output folder must hold `main.tex`, the chapters' `.tex`, a build's `main.aux` and `main.bbl`, `wordcounts.tex`
and `My Library.bib`; the pictures folder each figure's picture as `<label>.png` at 300 dpi (`fig-design.png` for
`fig:design`). Warnings (what could not be represented) are printed.
