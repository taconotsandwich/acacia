use std::sync::Arc;

use acacia_audio_core::RenderLimits;

#[derive(Clone)]
pub struct RenderResources {
    pub meters: Arc<super::graph::prepared_meters::PreparedMeters>,
    pub reverb_telemetry: Arc<super::reverb_telemetry::ReverbSendTelemetry>,
    pub physical_voices: usize,
    pub limits: RenderLimits,
    pub sample_rate: u32,
    pub mix_layout: Arc<crate::state::prepared_layout::PreparedLayout>,
}
