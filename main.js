// LaTeX. The plugin is Rust compiled to latex.wasm (core/); this file only hands it Obsidian. The .wasm carries its own
// JavaScript bindings in a custom section, "glue" (../pack), so this is the only JavaScript file. Source and licence
// (MIT): https://github.com/Gameboard-dev/latex
const obsidian = require("obsidian");
// A release has the module here, base64-encoded (pack: Obsidian installs only main.js, manifest.json and styles.css).
const WASM = null;
// The Word writer (docx/), a module of its own compiled only when a Word document is first written, and its bindings
// as a function (pack writes both in; until then they are read from latex_docx.wasm beside this file).
const WASM_DOCX = null;
const GLUE_DOCX = null;

module.exports = class LaTeX extends obsidian.Plugin {
  async onload() {
    const bytes = WASM
      ? Uint8Array.from(atob(WASM), (c) => c.charCodeAt(0))
      : await this.app.vault.adapter.readBinary(`${this.manifest.dir}/latex.wasm`);
    const module = await WebAssembly.compile(bytes);
    const glue = new TextDecoder().decode(WebAssembly.Module.customSections(module, "glue")[0]);
    const rust = new Function(`${glue}\nreturn wasm_bindgen;`)();
    // asynchronously: a browser may refuse a synchronous WebAssembly.Instance over 4 KB on the main thread
    // (Chrome 111 on Android, "WebAssembly.Instance is disallowed on the main thread")
    await rust({ module_or_path: module });
    this.rust = rust.start(this, obsidian, typeof require === "function" ? require : null, module, glue);
  }

  // The Word writer's calls (pictures, write), loaded once, on first use (core/src/word.rs).
  async loadDocx() {
    if (!this.docx) {
      const bytes = WASM_DOCX
        ? Uint8Array.from(atob(WASM_DOCX), (c) => c.charCodeAt(0))
        : await this.app.vault.adapter.readBinary(`${this.manifest.dir}/latex_docx.wasm`);
      const module = await WebAssembly.compile(bytes);
      const bindgen = GLUE_DOCX
        ? GLUE_DOCX()
        : new Function(`${new TextDecoder().decode(WebAssembly.Module.customSections(module, "glue")[0])}\nreturn wasm_bindgen;`)();
      await bindgen({ module_or_path: module });
      this.docx = bindgen;
    }
    return this.docx;
  }

  onunload() {
    this.rust?.unload();
  }
};
