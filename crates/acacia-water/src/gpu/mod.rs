mod cascade;
mod draw;
mod motion;
pub(crate) mod pipelines;
mod scene;
mod surface;
mod system;

use acacia_gpu::api::CommandEncoder;
use acacia_gpu::{GpuDevice, GpuError};

use crate::{CPU_RESOLUTION, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT, WaveSpectrum};
use cascade::GpuCascade;
use pipelines::WavePipelines;

pub(crate) use system::{WaterGpuFields, update_gpu_water};

pub(crate) struct GpuWaveField {
    pub(crate) cascades: Vec<GpuCascade>,
}

impl GpuWaveField {
    pub(crate) fn new(
        gpu: &GpuDevice,
        pipelines: &WavePipelines,
        spectrum: &WaveSpectrum,
        choppiness: f32,
        seed: u64,
        visual_resolution: u32,
    ) -> Result<Self, GpuError> {
        if !matches!(visual_resolution, 64 | 128 | 256) {
            return Err(GpuError::Command(
                "water visual resolution must be 64, 128 or 256".into(),
            ));
        }
        let cascades = OCEAN_CASCADES
            .iter()
            .enumerate()
            .map(|(index, cascade)| {
                let resolution = if index < PHYSICAL_CASCADE_COUNT {
                    CPU_RESOLUTION as u32
                } else {
                    visual_resolution
                };
                GpuCascade::new(
                    gpu,
                    pipelines,
                    spectrum,
                    (cascade, index as u32),
                    choppiness,
                    seed,
                    resolution,
                )
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { cascades })
    }

    pub(crate) fn encode(
        &mut self,
        encoder: &mut CommandEncoder,
        pipelines: &WavePipelines,
        time: f64,
    ) -> Result<(), GpuError> {
        if !time.is_finite() {
            return Err(GpuError::Command("water time must be finite".into()));
        }
        for cascade in &mut self.cascades {
            cascade.encode(encoder, pipelines, time);
        }
        Ok(())
    }
}
