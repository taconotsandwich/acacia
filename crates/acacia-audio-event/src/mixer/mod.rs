#[cfg(feature = "wav")]
pub mod capture;
pub mod compensation;
pub mod control;
pub use acacia_audio_mixer::mixer::AudioDiagnosticsSnapshot;
pub use acacia_audio_mixer::mixer::BusCpuCost;
pub use acacia_audio_mixer::mixer::CpuCost;
pub use acacia_audio_mixer::mixer::RenderLimits;

pub use control::AudioMixer;

#[cfg(test)]
#[path = "../tests/seams/mixer/topology.rs"]
pub(crate) mod topology;

#[cfg(test)]
#[path = "../tests/seams/mixer/state.rs"]
pub(crate) mod state;

#[cfg(test)]
#[path = "../tests/seams/mixer/snapshots.rs"]
pub(crate) mod snapshots;

#[cfg(test)]
#[path = "../tests/seams/mixer/snapshot_ramp.rs"]
pub(crate) mod snapshot_ramp;

#[cfg(test)]
#[path = "../tests/seams/mixer/graph.rs"]
pub(crate) mod graph;

#[cfg(test)]
pub(crate) use acacia_audio_mixer::mixer::state::MixerEngine;
