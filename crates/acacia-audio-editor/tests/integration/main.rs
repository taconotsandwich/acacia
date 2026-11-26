//! The audio editor against the processes it works with.

extern crate acacia_audio_editor;
extern crate acacia_editor_ui;
// The Audio Graph window drives the graph package's routes.
#[cfg(feature = "graph")]
extern crate acacia_graph_editor;

#[path = "../../src/workloads/wait.rs"]
mod workloads;

mod driver;
use driver::{
    fixture_from, host_frame, managed_session_turn, run_until_idle, service_fixture_with,
};

mod support;
use support::*;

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

mod live_play_child;

// What the play start gives a Play session.
#[cfg(feature = "runtime")]
mod play;
