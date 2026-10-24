use std::sync::{Mutex, PoisonError};

use acacia_gpu::api::{Buffer, BufferInitDescriptor, BufferUsages};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_light3d::{AtmosphereTransmittance, PREFILTER_MIP_COUNT};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IblParamsGpu {
    mip_max: f32,
    enabled: u32,
    _pad: [u32; 2],
}

pub(super) struct LightingParameters {
    pub environment: [Buffer; 2],
    transmittance: Mutex<(AtmosphereTransmittance, Buffer)>,
}

impl LightingParameters {
    pub fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let environment = |enabled| {
            gpu.create_buffer_init(&BufferInitDescriptor {
                label: Some("lighting_environment_params"),
                contents: bytemuck::bytes_of(&IblParamsGpu {
                    mip_max: (PREFILTER_MIP_COUNT - 1) as f32,
                    enabled,
                    _pad: [0; 2],
                }),
                usage: BufferUsages::UNIFORM,
            })
        };
        let value = AtmosphereTransmittance::default();
        Ok(Self {
            environment: [environment(0)?, environment(1)?],
            transmittance: Mutex::new((value, transmittance_buffer(gpu, &value)?)),
        })
    }

    pub fn transmittance(
        &self,
        gpu: &GpuDevice,
        value: AtmosphereTransmittance,
    ) -> Result<Buffer, GpuError> {
        let mut slot = self
            .transmittance
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.0 != value {
            *slot = (value, transmittance_buffer(gpu, &value)?);
        }
        Ok(slot.1.clone())
    }
}

fn transmittance_buffer(
    gpu: &GpuDevice,
    value: &AtmosphereTransmittance,
) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some("lighting_atmosphere_transmittance"),
        contents: bytemuck::bytes_of(value),
        usage: BufferUsages::UNIFORM,
    })
}
