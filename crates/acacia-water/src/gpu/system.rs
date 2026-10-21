use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::CommandEncoderDescriptor;
use acacia_gpu::{GpuDevice, GpuDeviceId};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use super::{GpuWaveField, WavePipelines};
use crate::{WaterSurface, WaterSurfaces};

#[derive(Default)]
pub(crate) struct WaterGpuFields {
    device: Option<GpuDeviceId>,
    pipelines: Option<WavePipelines>,
    fields: HashMap<Entity, (WaterSurface, GpuWaveField)>,
}

impl Resource for WaterGpuFields {}

impl WaterGpuFields {
    fn update(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        surfaces: Vec<(Entity, WaterSurface)>,
        time: f64,
    ) -> Result<(), ShaderError> {
        if self.device != Some(gpu.id()) {
            self.fields.clear();
            self.pipelines = None;
            self.device = Some(gpu.id());
        }
        self.fields
            .retain(|entity, _| surfaces.iter().any(|(current, _)| current == entity));
        if surfaces.is_empty() {
            return Ok(());
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(WavePipelines::new(gpu, library)?);
        }
        let pipelines = self
            .pipelines
            .as_ref()
            .expect("water pipelines initialized");
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("water cascades"),
        });
        for (entity, authored) in surfaces {
            let rebuild = self
                .fields
                .get(&entity)
                .is_none_or(|(previous, _)| !previous.raises_the_same_waves_as(&authored));
            if rebuild {
                let field = GpuWaveField::new(
                    gpu,
                    pipelines,
                    &authored.spectrum(),
                    authored.choppiness,
                    u64::from(authored.seed),
                    128,
                )?;
                self.fields.insert(entity, (authored, field));
            }
            let (_, field) = self
                .fields
                .get_mut(&entity)
                .expect("water field initialized");
            field.encode(&mut encoder, pipelines, time)?;
        }
        gpu.submit(encoder.finish())?;
        Ok(())
    }
}

pub(crate) fn update_gpu_water(world: &mut World) {
    let water = world.resource::<WaterSurfaces>();
    let time = water.time();
    let surfaces = water
        .rendered_surfaces()
        .map(|(entity, authored)| (entity, authored.clone()))
        .collect();
    drop(water);
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(library) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    if let Err(error) = world
        .resource_mut::<WaterGpuFields>()
        .update(&gpu, &library, surfaces, time)
    {
        tracing::error!("water cascades failed: {error}");
    }
}
