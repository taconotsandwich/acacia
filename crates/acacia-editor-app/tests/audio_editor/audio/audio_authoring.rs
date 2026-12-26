//! The audio editor's authoring workflows in the running editor, one module per
//! part of the editor. The shared driver is `crate::audio_documents::Documents`.

mod audio_audition;
mod audio_delivery;
mod audio_event;
#[cfg(feature = "audio-editor-graph-tests")]
mod audio_graph;
mod audio_media;
mod audio_mixer;
mod audio_monitor;
mod audio_music;
#[cfg(feature = "audio-editor-graph-tests")]
mod audio_qualification;
mod audio_remote;
mod audio_spatial;
mod audio_sync;
#[cfg(feature = "editor-package-acacia-timeline")]
mod audio_timeline;
