use acacia_audio_core::AudioBusId;
use serde::{Deserialize, Serialize};
/// A bus's HDR window as the render last ran it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BusHdrInspection {
    pub bus: AudioBusId,
    pub threshold_db: f32,
    pub ratio: f32,
    /// How far the window is lowering what runs under it, in positive dB.
    pub reduction_db: f32,
}
