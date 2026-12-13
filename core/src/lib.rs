//! LaTeX: an Obsidian plugin in Rust. main.js (the only JavaScript, a few lines) loads this module and calls `start`
//! (app). Each note in the notes folder becomes its LaTeX chapter by fixed rules (convert) whenever it is saved, and the
//! document is compiled once the notes have been quiet for a while (compile, pipeline), with every step in a log and the
//! status bar; the chapters and logs may be in the vault or anywhere on the computer (files). The compiled PDF is shown
//! beside the chapter notes and scrolled with them (scroll), through the build's SyncTeX file (synctex). In Obsidian
//! only, the glossary's entries and the appendix's sections may be coloured by whether the document refers to them
//! (used decides, shown draws). The same output may also be written as a
//! Word document (word), by a module of its own (../docx) loaded only then.

pub use obsidian_kit::js; // shared with the other plugins (../../shared)

mod app;
mod compile;
mod device;
mod word;
pub mod convert;
mod files;
mod ignis;
mod host;
pub mod order;
pub mod pdf;
pub mod pipeline;
pub mod preview;
mod remote;
mod scroll;
pub mod splice;
pub mod starter;
pub mod synctex;
pub mod used;
mod shown;
pub mod wordcount;
