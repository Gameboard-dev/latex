//! The Word document: the output folder's files handed to the Word writer (../docx, a module of its own that main.js
//! loads on first use, so that its size is not on every start), and the result written as `<main>.docx` beside the
//! PDF. After each successful full build when the setting "Also write a Word document" is on, and on the command
//! "Write the Word document" (also in the notes folder's right-click menu).
//!
//! The figures' pictures are the PDFs LaTeX made of them (`tc/<chapter>-<n>.pdf`, Cache TikZ pictures; an
//! `\includegraphics` file as it is), turned into PNG images by Obsidian's own PDF renderer (pdf.js, `loadPdfJs`), so
//! no other program is needed. A picture that cannot be made is left out with a message in the log.
//!
//! References: <https://docs.obsidian.md/Reference/TypeScript+API/loadPdfJs>, pdf.js's getDocument, getPage,
//! getViewport and render (<https://mozilla.github.io/pdf.js/api/>), HTMLCanvasElement.toBlob
//! (<https://developer.mozilla.org/en-US/docs/Web/API/HTMLCanvasElement/toBlob>).

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::app::with;
use crate::files::{self, Place};
use crate::js::{self, call, get, global, obj, set, str};

/// The resolution pictures are made at: sharp in print, and the size LaTeX drew them at in Word.
const DPI: f64 = 300.0;

/// `f.apply(this, args)` with its exception as the error (js::invoke swallows it).
fn try_call(o: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let f = get(o, method).dyn_into::<Function>().map_err(|_| format!("no function {method}"))?;
    let a = Array::new();
    args.iter().for_each(|v| _ = a.push(v));
    Reflect::apply(&f, o, &a).map_err(|e| files::reason(&e))
}

/// Whether a main.aux comes from a build that got through the document: one that stopped in the preamble leaves only
/// `\relax` (2026-12-14: the Word document was written then, every number `??` and every picture missing).
fn built(aux: &str) -> bool {
    aux.contains("\\newlabel{") || aux.contains("\\@writefile{toc}")
}

/// The names of `\input{name}` lines (outside comments) of the main file.
fn inputs(main: &str) -> Vec<String> {
    main.lines()
        .map(|l| l.split('%').next().unwrap_or(""))
        .filter_map(|l| l.trim().strip_prefix("\\input{").and_then(|r| r.split('}').next()))
        .map(String::from)
        .collect()
}

/// Writes the Word document; `asked`: from the command (a notice says how it went), not after a build.
pub async fn write(asked: bool) {
    let result = run().await;
    with(|a| {
        match &result {
            Ok((line, warnings)) => {
                a.log(&format!("{line}{}", warnings.iter().map(|w| format!("\n  warning: {w}")).collect::<String>()));
                if asked {
                    a.notice(line);
                }
            }
            Err(e) => {
                a.log(&format!("Word document not written: {e}"));
                if asked {
                    a.notice(&format!("Word document not written: {e}"));
                }
            }
        }
        a.show();
    });
}

async fn run() -> Result<(String, Vec<String>), String> {
    let (out, main_name, plugin, obs, bib, counts, template, o) = with(|a| {
        let s = &a.settings;
        (a.out(), s.main(), a.plugin.clone(), a.obs.clone(), a.bib_place(), a.out().join(&s.counts_file), s.docx_template.trim().to_string(), a.options())
    })
    .ok_or("the plugin is unloaded")?;
    let main = files::read(&out.join(&format!("{main_name}.tex"))).await.ok_or(format!("no {main_name}.tex in the output folder"))?;
    let aux = files::read(&out.join(&format!("{main_name}.aux"))).await.unwrap_or_default();
    if !built(&aux) {
        return Err(format!("no PDF has been built yet ({main_name}.aux holds no numbers): fix the build first (see its errors above), since the Word document takes LaTeX's numbers and pictures from it"));
    }

    // the input: the main file, the files it inputs, the last build's numbers and citations, the .bib and the counts
    let file_texts = Object::new();
    for name in inputs(&main) {
        if let Some(t) = files::read(&out.join(&format!("{name}.tex"))).await {
            set(&file_texts, &name, t);
        }
    }
    let lists: Array = o.lists.iter().map(|(p, c, l)| JsValue::from(Array::of3(&p.into(), &c.into(), &l.into()))).collect();
    let input = obj! {
        main: main.as_str(),
        files: file_texts,
        aux: aux.as_str(),
        bbl: files::read(&out.join(&format!("{main_name}.bbl"))).await.unwrap_or_default(),
        bib: files::read(&bib).await.unwrap_or_default(),
        counts: files::read(&counts).await.unwrap_or_default(),
        lists: lists,
        titlePrefix: o.title_prefix.as_str(),
        makeTitle: o.make_title.as_str(),
        listingEnv: o.listing_env.as_str(),
        termCommand: o.term.as_str(),
    };
    let template_bytes = if template.is_empty() {
        Vec::new()
    } else {
        files::read_bytes(&Place::Vault(files::vault_path(&template))).await.ok_or(format!("the Word template {template} is not in the vault (setting Word template)"))?
    };

    // the writer, loaded on first use
    let docx = js::wait(call!(plugin, loadDocx)).await.map_err(|e| format!("the Word writer could not be loaded: {}", files::reason(&e)))?;

    // the pictures, made from LaTeX's PDFs of them
    let wanted = try_call(&docx, "pictures", std::slice::from_ref(&input))?;
    let pictures = Object::new();
    let mut warnings = Vec::new();
    let mut made = 0;
    for p in Array::from(&wanted).iter() {
        let (file, index) = (str(&get(&p, "file")), get(&p, "index").as_f64().unwrap_or(0.0) as usize);
        let what = get(&p, "label").as_string().unwrap_or_else(|| format!("picture {} of {file}", index + 1));
        let source = match get(&p, "graphics").as_string() {
            Some(g) => out.join(&g),
            None => out.join(&format!("tc/{file}-{index}.pdf")),
        };
        let name = match &source {
            Place::Vault(v) | Place::Disk(v) => v.clone(),
        };
        let Some(bytes) = files::read_bytes(&source).await else {
            warnings.push(format!("{what}: no picture ({name} is missing; LaTeX makes it with Cache TikZ pictures on and a full build)"));
            continue;
        };
        let png = if bytes.starts_with(b"%PDF") {
            match rasterise(&obs, &bytes, DPI).await {
                Ok(png) => png,
                Err(e) => {
                    warnings.push(format!("{what}: the picture could not be made from {name} ({e})"));
                    continue;
                }
            }
        } else if bytes.starts_with(b"\x89PNG") {
            bytes
        } else {
            warnings.push(format!("{what}: {name} is neither a PDF nor a PNG, so it is left out"));
            continue;
        };
        set(&pictures, &format!("{file}#{index}"), Uint8Array::from(png.as_slice()));
        made += 1;
    }

    let written = try_call(&docx, "write", &[input, Uint8Array::from(template_bytes.as_slice()).into(), pictures.into(), JsValue::from(DPI)])?;
    let bytes = Uint8Array::new(&get(&written, "bytes")).to_vec();
    warnings.extend(Array::from(&get(&written, "warnings")).iter().map(|w| str(&w)));
    let target = out.join(&format!("{main_name}.docx"));
    files::write_bytes(&target, &bytes).await.map_err(|e| format!("could not write {main_name}.docx: {e}"))?;
    let place = with(|a| target.shown(&a.vault_name())).unwrap_or_default();
    Ok((format!("Word document: {place} ({} KB, {made} pictures, {} warnings)", bytes.len() / 1024, warnings.len()), warnings))
}

/// A PDF's first page as a PNG at `dpi`, drawn by Obsidian's pdf.js on a canvas.
async fn rasterise(obs: &JsValue, pdf: &[u8], dpi: f64) -> Result<Vec<u8>, String> {
    let fail = |e: JsValue| files::reason(&e);
    let lib = js::wait(try_call(obs, "loadPdfJs", &[])?).await.map_err(fail)?;
    let task = try_call(&lib, "getDocument", &[obj! { data: Uint8Array::from(pdf) }])?;
    let doc = js::wait(get(&task, "promise")).await.map_err(fail)?;
    let result = async {
        let page = js::wait(try_call(&doc, "getPage", &[JsValue::from(1)])?).await.map_err(fail)?;
        let viewport = try_call(&page, "getViewport", &[obj! { scale: dpi / 72.0 }])?;
        let canvas = call!(get(&global(), "document"), createElement, "canvas");
        set(&canvas, "width", get(&viewport, "width").as_f64().unwrap_or(1.0).ceil());
        set(&canvas, "height", get(&viewport, "height").as_f64().unwrap_or(1.0).ceil());
        let context = call!(canvas, getContext, "2d");
        let render = try_call(&page, "render", &[obj! { canvasContext: context, viewport: viewport }])?;
        js::wait(get(&render, "promise")).await.map_err(fail)?;
        let blob = js::wait(Promise::new(&mut |resolve, _| _ = call!(canvas, toBlob, resolve, "image/png")).into()).await.map_err(fail)?;
        if blob.is_null() {
            return Err("the canvas gave no image".to_string());
        }
        let buffer = js::wait(call!(blob, arrayBuffer)).await.map_err(fail)?;
        Ok(Uint8Array::new(&buffer).to_vec())
    }
    .await;
    _ = call!(doc, destroy);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_aux_from_a_build_that_stopped() {
        assert!(!built("\\relax \n\\gdef \\@abspage@last{1}\n"));
        assert!(built("\\relax \n\\newlabel{sec:intro}{{1}{1}{Introduction}{section.1}{}}\n"));
    }

    #[test]
    fn inputs_of_the_main_file() {
        let main = "\\input{0-preamble}\n% \\input{old}\n\\begin{document}\n\\input{1-title_page}  % the title\n\\input{3-introduction}\n";
        assert_eq!(inputs(main), ["0-preamble", "1-title_page", "3-introduction"]);
    }
}
