//! The colours of the glossary's entries and the appendix's sections in Obsidian (settings "Show used glossary items"
//! and "Show used appendix items"): a heading green when a note in the PDF refers to it, red when none does (used.rs
//! decides), with a tooltip that says where from. Only Obsidian's view changes: a CodeMirror line decoration in Live
//! Preview and Source mode, a class on the heading in Reading view. The note, its .tex and the PDF are never touched.
//!
//! References: Obsidian's editor extensions (<https://docs.obsidian.md/Plugins/Editor/Editor+extensions>) and Markdown
//! post-processors (<https://docs.obsidian.md/Reference/TypeScript+API/Plugin/registerMarkdownPostProcessor>), CodeMirror's
//! view plugins and line decorations (<https://codemirror.net/docs/ref/#view.ViewPlugin^define>,
//! <https://codemirror.net/docs/ref/#view.Decoration^line>, <https://codemirror.net/docs/ref/#state.RangeSetBuilder>,
//! <https://codemirror.net/docs/ref/#state.RangeSet.map>).

use std::collections::HashMap;

use js_sys::{Array, Function};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::app::{with, App};
use crate::files::vault_path;
use crate::js::{self, call, f0, f1, f2, get, new, obj, set, str};
use crate::used::{self, Role, Usage};

/// Pause after typing in the glossary or the appendix before its headings are found again, in milliseconds (meanwhile
/// the colours follow the edit through CodeMirror's mapping).
const REDRAW_DELAY: f64 = 300.0;
const USED: &str = "latex-item-used";
const UNUSED: &str = "latex-item-unused";

struct Ed {
    view: JsValue,
    /// What CodeMirror holds for this editor: `{ decorations, update, destroy }`.
    value: JsValue,
    path: String,
    timer: Option<f64>,
}

#[derive(Default)]
pub struct Shown {
    /// `@codemirror/view`, `@codemirror/state`, and the effect that makes an editor read its decorations again; None
    /// without `require` (Reading view is coloured all the same).
    cm: Option<(JsValue, JsValue, JsValue)>,
    editors: HashMap<u32, Ed>,
    next: u32,
    /// The notes have been read (load_notes): until then nothing is coloured or written (every item would be unused).
    pub loaded: bool,
    pub usage: Usage,
    /// The report last written to the output folder (used::REPORT_FILE), so that it is written only when it changes.
    report: String,
    /// Reading view: for a note's path, each item's heading -> (used, why), from the saved note; emptied whenever the
    /// usage or a note changes.
    reading: HashMap<String, HashMap<String, (bool, String)>>,
}

/// The editor extension and the Reading-view post-processor, registered during onload (Obsidian needs both then), with
/// the app already in place and outside its state: CodeMirror creates the view plugin for open editors at once.
pub fn register(plugin: &JsValue, require: &JsValue) {
    let req = |m: &str| require.dyn_ref::<Function>().and_then(|r| r.call1(&JsValue::NULL, &m.into()).ok()).filter(|v| v.is_object());
    if let (Some(cmv), Some(cms)) = (req("@codemirror/view"), req("@codemirror/state")) {
        let none = get(&get(&cmv, "Decoration"), "none");
        let refresh = call!(get(&cms, "StateEffect"), define);
        with(|a| a.shown.cm = Some((cmv.clone(), cms, refresh)));
        call!(plugin, registerEditorExtension, extension(&cmv, none));
    }
    call!(plugin, registerMarkdownPostProcessor, f2(|el, ctx| {
        let path = str(&get(&ctx, "sourcePath"));
        with(|a| a.paint(&el, &path));
        JsValue::UNDEFINED
    }));
}

/// `ViewPlugin.define(view => value, { decorations: v => v.decorations })`.
fn extension(cmv: &JsValue, none: JsValue) -> JsValue {
    let create = f1(move |view| {
        let value = obj! { decorations: none.clone() };
        let id = with(|a| a.add_editor(view, value.clone())).unwrap_or(0);
        set(&value, "update", f1(move |u| {
            with(|a| a.update_editor(id, &u));
            JsValue::UNDEFINED
        }));
        set(&value, "destroy", f0(move || _ = with(|a| a.drop_editor(id))));
        value
    });
    call!(get(cmv, "ViewPlugin"), define, create, obj! { decorations: f1(|v| get(&v, "decorations")) })
}

/// Every open editor and Reading view coloured again: after the usage changed or a setting was turned on or off. Call
/// it outside the app's state (from a timer): dispatching runs the editor's update at once.
pub fn repaint_all() {
    let ids = with(|a| a.shown.editors.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
    ids.into_iter().for_each(refresh_one);
    with(|a| a.repaint_reading());
}

/// One editor coloured again (after typing paused, or for `repaint_all`); nothing if it has closed.
fn refresh_one(id: u32) {
    let Some(Some((view, effect))) = with(|a| {
        a.redraw(id);
        let effect = a.shown.cm.as_ref()?.2.clone();
        Some((a.shown.editors.get(&id)?.view.clone(), effect))
    }) else {
        return;
    };
    call!(view, dispatch, obj! { effects: call!(effect, of, JsValue::NULL) });
}

impl App {
    /// The role an open note's colours come from: the glossary's or the appendix's, while its setting is on.
    fn role_of(&self, path: &str) -> Option<Role> {
        let stem = self.note_name(path)?.trim_end_matches(".md").to_string();
        let l = self.layout();
        if self.settings.show_used_glossary && l.glossary.as_deref() == Some(stem.as_str()) {
            Some(Role::Glossary)
        } else if self.settings.show_used_appendix && l.appendix.as_deref() == Some(stem.as_str()) {
            Some(Role::Appendix)
        } else {
            None
        }
    }

    /// The glossary entries and appendix sections in use, found again from the saved notes (after the notes are read, a
    /// note of the folder saved, deleted or renamed, a chapter turned on or off, or one of the two settings changed).
    /// The report in the output folder is written again when it changes, whether or not the colours are shown; the open
    /// views are coloured again when the usage changes, or always with `force`. Nothing before the notes are read.
    pub(crate) fn refresh_usage(&mut self, force: bool) {
        if !self.shown.loaded {
            return;
        }
        let l = self.layout();
        let notes: Vec<used::Note> =
            self.notes.iter().map(|(name, text)| used::Note { stem: name.trim_end_matches(".md"), text, included: !self.left_out(name) }).collect();
        let usage = used::usage(&notes, l.glossary.as_deref(), l.appendix.as_deref(), true, true);
        let folder = vault_path(&self.settings.notes_folder);
        let part = |stem: &Option<String>| {
            let name = format!("{}.md", stem.as_deref()?);
            let text = self.notes.get(&name)?;
            // a glossary note named elsewhere in the vault (Glossary/Terms.md) is not in the notes folder
            let external = self.external_glossary().filter(|p| p.rsplit('/').next() == Some(name.as_str()));
            let path = external.unwrap_or_else(|| if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") });
            Some(used::Part { path, text, included: !self.left_out(&name) })
        };
        let report = used::report(part(&l.glossary), part(&l.appendix), &usage);
        if report != self.shown.report {
            self.shown.report = report.clone();
            let place = self.out().join(used::REPORT_FILE);
            js::spawn(async move {
                if let Err(e) = crate::files::write(&place, &report).await {
                    with(|a| a.log(&format!("could not write {}: {e}; the list of used glossary and appendix items is out of date until the next save", used::REPORT_FILE)));
                }
            });
        }
        self.shown.reading.clear();
        if force || usage != self.shown.usage {
            self.shown.usage = usage;
            js::timeout(0.0, repaint_all);
        }
    }

    fn add_editor(&mut self, view: JsValue, value: JsValue) -> u32 {
        self.shown.next += 1;
        let id = self.shown.next;
        let path = editor_path(&self.obs, &view);
        self.shown.editors.insert(id, Ed { view, value, path, timer: None });
        self.redraw(id); // CodeMirror reads the decorations after creating the plugin
        id
    }

    fn update_editor(&mut self, id: u32, u: &JsValue) {
        let path = editor_path(&self.obs, &get(u, "view"));
        let coloured = self.role_of(&path).is_some();
        let Some(ed) = self.shown.editors.get_mut(&id) else { return };
        if path != ed.path {
            ed.path = path; // another note in this editor
            self.redraw(id);
        } else if get(u, "docChanged").is_truthy() && coloured {
            set(&ed.value, "decorations", call!(get(&ed.value, "decorations"), map, get(u, "changes")));
            if let Some(t) = ed.timer.take() {
                js::clear_timeout(t);
            }
            ed.timer = Some(js::timeout(REDRAW_DELAY, move || {
                with(|a| a.shown.editors.get_mut(&id).map(|ed| ed.timer = None));
                refresh_one(id);
            }));
        }
    }

    fn drop_editor(&mut self, id: u32) {
        if let Some(t) = self.shown.editors.remove(&id).and_then(|e| e.timer) {
            js::clear_timeout(t);
        }
    }

    /// An editor's decorations from its text as it is now: one line decoration on each item's heading, green or red,
    /// with its tooltip; none for another note, while the setting is off, or before the notes are read.
    fn redraw(&mut self, id: u32) {
        let Some(ed) = self.shown.editors.get(&id) else { return };
        let Some((cmv, cms, _)) = &self.shown.cm else { return };
        let decoration = get(cmv, "Decoration");
        let role = self.role_of(&ed.path).filter(|_| self.shown.loaded);
        let Some(role) = role else {
            set(&ed.value, "decorations", get(&decoration, "none"));
            return;
        };
        let doc = get(&get(&ed.view, "state"), "doc");
        let items = used::items(&str(&call!(doc, toString)), role, &self.shown.usage);
        let count = get(&doc, "lines").as_f64().unwrap_or(0.0) as usize;
        let b = new(&get(cms, "RangeSetBuilder"), &[]);
        for it in items.iter().filter(|it| it.line < count) {
            let start = get(&call!(doc, line, (it.line + 1) as f64), "from"); // CodeMirror counts lines from 1
            let deco = call!(decoration, line, obj! { class: if it.used { USED } else { UNUSED }, attributes: obj! { title: it.why.as_str() } });
            call!(b, add, start.clone(), start, deco);
        }
        set(&ed.value, "decorations", call!(b, finish));
    }

    /// Reading view: each heading under `el` (a section Obsidian has just drawn, or a whole view) coloured as its item
    /// is, or cleared of the colour (another note, or the setting off).
    pub(crate) fn paint(&mut self, el: &JsValue, path: &str) {
        let map = if self.reading_items(path) { self.shown.reading.get(path) } else { None };
        let heads = call!(el, querySelectorAll, "h1, h2, h3, h4, h5, h6");
        let n = get(&heads, "length").as_f64().unwrap_or(0.0) as u32;
        for i in 0..n {
            let h = call!(heads, item, i);
            let classes = get(&h, "classList");
            let ours = call!(classes, contains, USED).is_truthy() || call!(classes, contains, UNUSED).is_truthy();
            call!(classes, remove, USED, UNUSED);
            let heading = used::heading_key(&str(&call!(h, getAttribute, "data-heading")));
            match map.and_then(|m| m.get(&heading)) {
                Some((used, why)) => {
                    call!(classes, add, if *used { USED } else { UNUSED });
                    call!(h, setAttribute, "title", why.as_str());
                }
                None if ours => _ = call!(h, removeAttribute, "title"),
                None => {}
            }
        }
    }

    /// Whether a note in Reading view is coloured; if it is, its items by heading are in `shown.reading`, from its saved
    /// text (kept until the usage or a note changes, since Obsidian calls `paint` once for each section it draws).
    fn reading_items(&mut self, path: &str) -> bool {
        let Some(role) = self.role_of(path).filter(|_| self.shown.loaded) else { return false };
        if self.shown.reading.contains_key(path) {
            return true;
        }
        let Some(text) = self.note_name(path).and_then(|n| self.notes.get(&n)) else { return false };
        let m: HashMap<String, (bool, String)> = used::items(text, role, &self.shown.usage).into_iter().map(|it| (it.heading, (it.used, it.why))).collect();
        self.shown.reading.insert(path.to_string(), m);
        true
    }

    /// Every Reading view open on a note coloured again.
    fn repaint_reading(&mut self) {
        let workspace = get(&get(&self.plugin, "app"), "workspace");
        for leaf in Array::from(&call!(workspace, getLeavesOfType, "markdown")).iter() {
            let view = get(&leaf, "view");
            let path = str(&get(&get(&view, "file"), "path"));
            let container = get(&get(&view, "previewMode"), "containerEl");
            if !path.is_empty() && container.is_object() {
                self.paint(&container, &path);
            }
        }
    }
}

/// The note an editor shows (Obsidian's `editorInfoField`, <https://docs.obsidian.md/Reference/TypeScript+API/editorInfoField>).
fn editor_path(obs: &JsValue, view: &JsValue) -> String {
    let info = call!(get(view, "state"), field, get(obs, "editorInfoField"), false);
    str(&get(&get(&info, "file"), "path"))
}
