//! Interactive music authoring in the running editor.

#[path = "audio_music/matrix.rs"]
mod matrix;
#[path = "audio_music/played.rs"]
mod played;
#[path = "audio_music/playlist.rs"]
pub(super) mod playlist;
#[path = "audio_music/segment.rs"]
mod segment;
#[path = "audio_music/stage.rs"]
pub(super) mod stage;
#[path = "audio_music/stinger.rs"]
mod stinger;
#[path = "audio_music/timeline.rs"]
mod timeline;
