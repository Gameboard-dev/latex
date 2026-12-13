//! The module's calls, as the plugin makes them through wasm-bindgen (core/src/word.rs). The plugin reads the files and
//! makes the pictures; this module only reads text and writes bytes.
//!
//! The input object: `{ main, files: { "<name>": "<text of name.tex>" }, aux, bbl, bib, counts, lists: [[prefix,
//! command, label prefix], ...], titlePrefix, makeTitle, listingEnv }`, the output folder's files by name, so that
//! `\input{name}` reads `files[name]`.

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

use crate::read::{Picture, Setup};
use crate::{Image, Sources};

fn text(o: &JsValue, k: &str) -> String {
    Reflect::get(o, &JsValue::from_str(k)).ok().and_then(|v| v.as_string()).unwrap_or_default()
}

fn set(o: &JsValue, k: &str, v: impl Into<JsValue>) {
    let _ = Reflect::set(o, &JsValue::from_str(k), &v.into());
}

/// The input's parts that are not text: the files, the labelled lists.
struct Input {
    main: String,
    files: JsValue,
    lists: Vec<(String, String, String)>,
    title_prefix: String,
    make_title: String,
    listing_env: String,
    term: String,
}

fn input(o: &JsValue) -> Input {
    let lists = Reflect::get(o, &JsValue::from_str("lists"))
        .ok()
        .map(|a| {
            Array::from(&a)
                .iter()
                .filter_map(|t| {
                    let t = Array::from(&t);
                    Some((t.get(0).as_string()?, t.get(1).as_string()?, t.get(2).as_string()?))
                })
                .collect()
        })
        .unwrap_or_default();
    Input {
        main: text(o, "main"),
        files: Reflect::get(o, &JsValue::from_str("files")).unwrap_or(JsValue::UNDEFINED),
        lists,
        title_prefix: text(o, "titlePrefix"),
        make_title: text(o, "makeTitle"),
        listing_env: text(o, "listingEnv"),
        term: Some(text(o, "termCommand")).filter(|t| !t.is_empty()).unwrap_or_else(|| "term".into()),
    }
}

impl Input {
    fn setup(&self) -> Setup<'_> {
        Setup { lists: &self.lists, title_prefix: &self.title_prefix, make_title: &self.make_title, listing_env: &self.listing_env, term: &self.term }
    }

    fn file(&self, name: &str) -> Option<String> {
        Reflect::get(&self.files, &JsValue::from_str(name)).ok().and_then(|v| v.as_string())
    }
}

/// The pictures the document needs: `[{ file, index, label, tikz, graphics }]`, where `tikz` is whether it is a TikZ
/// picture (made by LaTeX as `tc/<file>-<index>.pdf`) and `graphics` an `\includegraphics` file or null.
#[wasm_bindgen]
pub fn pictures(input_object: JsValue) -> JsValue {
    let i = input(&input_object);
    let list = Array::new();
    for p in crate::pictures(&i.main, &|n| i.file(n), &i.setup()) {
        let o: JsValue = Object::new().into();
        set(&o, "file", p.file.as_str());
        set(&o, "index", p.index as f64);
        set(&o, "label", p.label.as_deref().map(JsValue::from_str).unwrap_or(JsValue::NULL));
        set(&o, "tikz", p.tikz.is_some());
        set(&o, "graphics", p.graphics.as_deref().map(JsValue::from_str).unwrap_or(JsValue::NULL));
        list.push(&o);
    }
    list.into()
}

/// The .docx: `{ bytes: Uint8Array, warnings: [string] }`, or an error message. `template` is the template's bytes
/// (empty for the module's own); `pictures` maps `"<file>#<index>"` to a PNG made at `dpi`.
#[wasm_bindgen]
pub fn write(input_object: JsValue, template: Vec<u8>, pictures: JsValue, dpi: f32) -> Result<JsValue, JsValue> {
    let i = input(&input_object);
    let (aux, bbl, bib, counts) = (text(&input_object, "aux"), text(&input_object, "bbl"), text(&input_object, "bib"), text(&input_object, "counts"));
    let png = |p: &Picture| {
        let v = Reflect::get(&pictures, &JsValue::from_str(&format!("{}#{}", p.file, p.index))).ok()?;
        v.is_object().then(|| Image { png: Uint8Array::new(&v).to_vec(), dpi })
    };
    let sources = Sources {
        main: &i.main,
        input: &|n| i.file(n),
        aux: &aux,
        bbl: &bbl,
        bib: &bib,
        counts: &counts,
        template: (!template.is_empty()).then_some(template.as_slice()),
        setup: i.setup(),
        pictures: &png,
    };
    let w = crate::write(&sources).map_err(|e| JsValue::from_str(&e))?;
    let o: JsValue = Object::new().into();
    set(&o, "bytes", Uint8Array::from(w.bytes.as_slice()));
    set(&o, "warnings", w.warnings.iter().map(|x| JsValue::from_str(x)).collect::<Array>());
    Ok(o)
}
