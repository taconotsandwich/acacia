//! Bank, conversion, localization, dialogue and output settings authoring in the running editor.

use crate::audio_documents::Documents;
use crate::*;

#[path = "audio_delivery/banks.rs"]
mod banks;
#[path = "audio_delivery/conversion.rs"]
mod conversion;
#[path = "audio_delivery/dialogue.rs"]
mod dialogue;
#[path = "audio_delivery/language.rs"]
mod language;
#[path = "audio_delivery/output.rs"]
mod output;

/// The id the project gave the asset imported from `path`.
fn asset_id(editor: &Documents, path: &'static str) -> String {
    editor
        .thread
        .handle()
        .with_services(move |services| {
            services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == path)
                .map(|asset| asset.id.clone())
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no asset at {path}"))
}

fn settle_on(editor: &mut Documents, id: &'static str, text: &str) {
    editor.settle(&format!("{id} shows {text:?}"), |editor| editor.shown(id) == text);
}

fn settle_in(editor: &mut Documents, id: &'static str, part: &str) {
    editor.settle(&format!("{id} names {part:?}"), |editor| {
        editor.shown(id).contains(part)
    });
}

/// Open the imported asset at `path` the way the asset browser does.
fn open_asset(editor: &mut Documents, path: &str) {
    let owned = path.to_owned();
    let opened = editor
        .thread
        .handle()
        .with_services(move |services| {
            let asset = services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == owned)
                .cloned()
                .ok_or_else(|| format!("no asset at {owned}"))?;
            services
                .open_asset_in_extension_window(&asset)
                .map_err(|error| error.to_string())
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    run_until_idle(&mut editor.app);
}
