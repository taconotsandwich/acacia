//! The acacia-audio package's editor. Each module holds one part of the audio
//! editor, and its documents live under `editor-assets/<module>/`, loaded as
//! `package://acacia-audio/<module>/<document>`.

#![forbid(unsafe_code)]

mod delivery;
mod event;
mod graph;
mod live;
mod media;
mod mixer;
mod music;
mod remote;
mod spatial;
mod sync;
mod timeline;

use acacia_editor_rs::{EditorGui, EditorWindow, editor_window};

acacia_editor_rs::package_asset!("audio.html");

#[derive(Default)]
struct AudioWindow;

#[editor_window(id = "acacia-audio.window", title = "Audio", category = "Audio")]
impl EditorWindow for AudioWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load("package://acacia-audio/audio.html")
    }
}
