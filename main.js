// LaTeX. The plugin is Rust compiled to latex.wasm (core/); this file only hands it Obsidian. The .wasm carries its own
// JavaScript bindings in a custom section, "glue" (../pack), so this is the only JavaScript file. Source and licence
// (MIT): https://github.com/Gameboard-dev/latex
const obsidian = require("obsidian");
// A release has the module here, base64-encoded (pack: Obsidian installs only main.js, manifest.json and styles.css).
const WASM = null;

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

  onunload() {
    this.rust?.unload();
  }
};
