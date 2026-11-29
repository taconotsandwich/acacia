//! The audio editor against the processes it works with.

extern crate acacia_audio_workspace_editor;
// The window frontend the shell loads managed windows through.
extern crate acacia_editor_app;
extern crate acacia_editor_ui;
// The Audio Graph window drives the graph package's routes.
#[cfg(feature = "graph")]
extern crate acacia_graph_editor;

mod driver;
use driver::{
    fixture_from, host_frame, managed_session_turn, run_until_idle, service_fixture_with,
};

mod support;
use support::*;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_app::register(&mut registry);
        acacia_editor_ui::register(&mut registry);
        acacia_audio_workspace_editor::register(&mut registry);
        acacia_audio_authoring_editor::register(&mut registry);
        acacia_audio_media_editor::register(&mut registry);
        acacia_audio_mixer_editor::register(&mut registry);
        acacia_audio_monitor_editor::register(&mut registry);
        acacia_audio_session_editor::register(&mut registry);
        acacia_audio_spatial_editor::register(&mut registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(&mut registry);
        #[cfg(feature = "timeline")]
        acacia_timeline_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}

#[path = "audio/transport.rs"]
mod transport;

#[path = "audio/audio_documents.rs"]
mod audio_documents;

#[path = "audio/audio_authoring.rs"]
mod audio_authoring;
#[path = "audio/audio_editor.rs"]
mod audio_editor;
#[path = "audio/audio_live.rs"]
mod audio_live;
#[path = "audio/audio_preview.rs"]
mod audio_preview;
