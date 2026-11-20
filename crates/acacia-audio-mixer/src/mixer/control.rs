use std::sync::Arc;

use super::RenderLimits;

#[derive(Clone)]
pub struct RenderResources {
    pub meters: Arc<super::prepared_meters::PreparedMeters>,
    pub physical_voices: usize,
    pub limits: RenderLimits,
    pub sample_rate: u32,
    pub mix_layout: Arc<crate::mixer::prepared_layout::PreparedLayout>,
}
