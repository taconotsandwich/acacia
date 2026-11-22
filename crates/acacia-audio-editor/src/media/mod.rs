//! Audio sources and media.

mod audition;
mod controls;
pub mod input;
pub mod midi;
pub mod recording;
pub mod waveform;
mod worker;
#[cfg(any(test, feature = "benchmarks"))]
pub(crate) use worker::run_checked;

pub use audition::ClipAuditionWindow;
pub use input::AudioInputWindow;
pub use midi::MidiSamplerWindow;
pub use recording::RecordingWindow;
