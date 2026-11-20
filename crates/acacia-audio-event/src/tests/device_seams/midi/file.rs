pub use acacia_audio_device::MidiFilePlayback;
pub use acacia_audio_mixer::midi::file::MidiFile;
pub use acacia_audio_mixer::midi::file::MidiFileEventKind;
pub use acacia_audio_mixer::midi::file::MidiFileOptions;
pub use acacia_audio_mixer::midi::file::MidiFileTimeline;

#[cfg(test)]
#[path = "../../midi/file_playback.rs"]
pub(crate) mod playback_tests;

#[cfg(test)]
#[path = "../../seams/midi/file/timeline.rs"]
pub(crate) mod timeline;

#[cfg(test)]
use std::sync::Arc;
