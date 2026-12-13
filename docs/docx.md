# The Word document (in progress)

The plugin can write the document as a Word file (`.docx`) beside the PDF, from the same output, by its own code: no
pandoc or other program. This page records the design and what works so far. The setting that turns it on is not
there yet; until then it is tried with the example program (below).

## How it is made

- **From the .tex, not the notes.** The chapters' `.tex` files in `main.tex`'s order are read back into a small
  document model (`core/src/docx/read.rs`). The notes therefore reach Word by the same conversion rules as they reach
  the PDF; there is one set of rules (convert.rs).
- **LaTeX's numbers.** Section, appendix, figure, table and equation numbers are those of the last LaTeX build's
  `main.aux`; citation numbers follow its `main.bbl`; word counts come from `wordcounts.tex`. A Word document written
  before any build prints `??` for references and counts sections itself.
- **Citations.** The bibliography is formatted by [hayagriva](https://github.com/typst/hayagriva) with the official
  IEEE style of the Citation Style Language project (`core/assets/csl/ieee.csl`, the file Zotero uses) and its en-US
  locale, both compiled in (CC BY-SA 3.0; attribution in THIRD-PARTY-LICENSES.txt). In the text a citation is printed
  as the PDF prints it: `[2, 7]`, `[8, p. 27]`, `Smith et al. [3]`, each number linked to its entry, in the text's
  colour.
- **The template.** The document is written into a copy of a Word template (`.docx` or `.dotx`): its styles, heading
  numbering, page setup, headers, footers and sections are kept, and its sample text is replaced. Headings use the
  template's Heading 1 to 3 and the list that numbers them; appendices keep LaTeX's letters; the title page, the
  executive summary and contents, and the main body take the template's first, second and last section.

## What works

Title page (with the total word count), headings with their numbers, paragraphs with bold, italic and code text,
lists (labelled items keep their labels), footnotes, web links, citations and the IEEE bibliography, cross-references
printed as LaTeX's numbers and linked, tables (plain), captions numbered with Word caption fields, the table of
contents (a field Word fills on opening), page breaks, and each section's word count.

## Not yet

Equations (written as their TeX for now), TikZ pictures (a placeholder), code listings, the glossary's list, and
equation numbers in Word's own form.

## Trying it

```
cargo run --release -p latex-core --example docx -- <output folder> <template.docx> <out.docx> [bib name]
```

The output folder must hold `main.tex`, the chapters' `.tex`, a build's `main.aux` and `main.bbl`, `wordcounts.tex`
and the `.bib` (default `My Library.bib`). Warnings (what could not be represented) are printed.
