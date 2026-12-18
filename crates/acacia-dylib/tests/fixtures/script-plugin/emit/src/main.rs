//! This fixture's script-manifest publisher.
//!
//! A plugin's scripts are published by an image they are *linked into*, exactly
//! as the build's generated inspection image publishes them: `extern crate`
//! makes the library a linker input, the renderer builds the document from the
//! records the `#[script]` and `#[data]` derives registered into this image's
//! slices, and the canonical text is what a consumer reads instead of loading
//! the plugin.
//!
//! Carrying it beside the plugin keeps a test that needs the document off
//! generating and compiling a crate of its own. It links the script host the
//! plugin reaches through the facade, which is the engine's side of the
//! boundary, so it is a package of its own and the plugin names only `acacia`.

extern crate script_plugin;

use acacia_script_host::manifest_json::render_manifest_from_registry;

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from) else {
        return fail("usage: script-plugin-emit <document path>".to_owned());
    };
    let document = match render_manifest_from_registry() {
        Ok(document) => document,
        Err(error) => return fail(error.to_string()),
    };
    let text = match document.to_canonical_json() {
        Ok(text) => text,
        Err(error) => return fail(error.to_string()),
    };
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        if let Err(error) = std::fs::create_dir_all(parent) {
            return fail(format!("create {}: {error}", parent.display()));
        }
    }
    match std::fs::write(&path, text) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => fail(format!("write {}: {error}", path.display())),
    }
}

fn fail(message: String) -> std::process::ExitCode {
    eprintln!("script-plugin-emit: {message}");
    std::process::ExitCode::FAILURE
}
