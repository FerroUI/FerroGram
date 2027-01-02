//! FerroGram for the browser, drawn by ProGPU with WebGPU.
//!
//! `wwwroot/main.js` loads the module, connects the page (`wwwroot/host.js`) and calls `runMain` with
//! the address of the page. The address may have the parameters `demo=1`, `theme=dark|light`, `api_id`
//! and `api_hash`, and `renderingMode=WebGPU|WebGL2|Software2D`.

#![cfg_attr(target_os = "emscripten", no_main)]

#[cfg(target_os = "emscripten")]
mod camera;
#[cfg(target_os = "emscripten")]
mod entry;
#[cfg(target_os = "emscripten")]
mod host;

#[cfg(not(target_os = "emscripten"))]
fn main() {
    eprintln!("This is the entry for the browser. Build it with FerroUI/scripts/build-browser.sh ferrogram-browser.");
}
