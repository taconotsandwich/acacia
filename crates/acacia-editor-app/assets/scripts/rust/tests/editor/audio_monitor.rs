//! Analysis, profiling and replay views in the running editor.

#[path = "audio_monitor/analysis.rs"]
mod analysis;
#[path = "audio_monitor/game.rs"]
pub(super) mod game;
#[path = "audio_monitor/profiler.rs"]
mod profiler;
#[path = "audio_monitor/recording.rs"]
mod recording;
#[path = "audio_monitor/voice_graph.rs"]
mod voice_graph;
