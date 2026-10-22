use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, Resource, World};
use acacia_gpu::api::{BindGroupLayout, CommandEncoderDescriptor, RenderPass};
use acacia_gpu::{BindGroupStore, GpuDevice, GpuDeviceId};
use acacia_material::{CameraUniformBuffer, LightBuffer3D};
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use glam::Vec3;

use super::draw::{place_water_feature, SurfacePipeline};
use super::surface::{surface_layout, SurfaceBinding};
use super::{GpuWaveField, WavePipelines};
use crate::{WaterKind, WaterSurface, WaterSurfaces};

/// The world's water on the GPU: each surface's cascades, kept moving with
/// the water's clock, and the pipeline that draws them.
#[derive(Default)]
pub(crate) struct WaterGpuFields {
    device: Option<GpuDeviceId>,
    pipelines: Option<WavePipelines>,
    surface_layout: Option<BindGroupLayout>,
    surface_pipeline: Option<SurfacePipeline>,
    fields: HashMap<Entity, PlacedField>,
}

impl Resource for WaterGpuFields {}

struct PlacedField {
    authored: WaterSurface,
    field: GpuWaveField,
    binding: SurfaceBinding,
}

impl WaterGpuFields {
    fn update(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        surfaces: Vec<(Entity, WaterSurface, Vec3)>,
        time: f64,
    ) -> Result<(), ShaderError> {
        if self.device != Some(gpu.id()) {
            *self = Self {
                device: Some(gpu.id()),
                ..Self::default()
            };
        }
        self.fields
            .retain(|entity, _| surfaces.iter().any(|(current, ..)| current == entity));
        if surfaces.is_empty() {
            return Ok(());
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(WavePipelines::new(gpu, library)?);
        }
        if self.surface_layout.is_none() {
            self.surface_layout = Some(surface_layout(gpu)?);
        }
        let pipelines = self.pipelines.as_ref().expect("water pipelines built");
        let layout = self.surface_layout.as_ref().expect("water layout built");
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("water cascades"),
        });
        for (entity, authored, origin) in surfaces {
            let rebuild = self
                .fields
                .get(&entity)
                .is_none_or(|placed| !placed.authored.raises_the_same_waves_as(&authored));
            if rebuild {
                let field = GpuWaveField::new(
                    gpu,
                    pipelines,
                    &authored.spectrum(),
                    authored.choppiness,
                    u64::from(authored.seed),
                    128,
                )?;
                let binding = SurfaceBinding::new(gpu, layout, &authored, &field)?;
                self.fields.insert(
                    entity,
                    PlacedField {
                        authored,
                        field,
                        binding,
                    },
                );
            } else if let Some(placed) = self.fields.get_mut(&entity) {
                // The same waves: only the optics may have changed.
                placed.authored = authored;
            }
            let placed = self.fields.get_mut(&entity).expect("water field placed");
            placed.field.encode(&mut encoder, pipelines, time)?;
            placed.binding.write(&mut encoder, &placed.authored, origin);
        }
        gpu.submit(encoder.finish())?;
        Ok(())
    }

    /// Build the surface pipeline for the targets of `settings`, reading
    /// the camera and the lights by `view_layouts`, unless it is built.
    fn prepare_pipeline(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        view_layouts: &[BindGroupLayout; 2],
        settings: &RenderTargetSettings,
    ) -> Result<(), ShaderError> {
        let Some(layout) = &self.surface_layout else {
            return Ok(());
        };
        if self
            .surface_pipeline
            .as_ref()
            .is_some_and(|pipeline| pipeline.draws_into(settings))
        {
            return Ok(());
        }
        let [camera, lights] = view_layouts;
        self.surface_pipeline = Some(SurfacePipeline::new(
            gpu,
            library,
            [camera, lights, layout],
            settings,
        )?);
        Ok(())
    }

    /// The surfaces the frame draws. Lakes are not drawn yet.
    fn drawn(&self) -> impl Iterator<Item = &PlacedField> {
        self.fields
            .values()
            .filter(|placed| placed.authored.kind == WaterKind::Ocean)
    }

    /// Draw the water into the view `world`'s camera uniforms describe.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        world: &World,
        resources: &RenderResources<'_>,
    ) {
        let Some(pipeline) = &self.surface_pipeline else {
            return;
        };
        let camera = world
            .get_resource::<CameraUniformBuffer>()
            .map(|camera| camera.bind_group);
        let lights = world
            .get_resource::<LightBuffer3D>()
            .map(|lights| lights.bind_group);
        let (Some(camera), Some(lights)) = (camera, lights) else {
            return;
        };
        let (Ok(camera), Ok(lights)) = (
            resources.bind_groups.get_group(camera),
            resources.bind_groups.get_group(lights),
        ) else {
            return;
        };
        pipeline.draw(
            pass,
            camera,
            lights,
            self.drawn().map(|placed| &placed.binding.group),
        );
    }
}

/// The layouts the water reads the view's camera and lights by.
fn view_layouts(world: &World) -> Option<[BindGroupLayout; 2]> {
    let camera = world.get_resource::<CameraUniformBuffer>()?.layout;
    let lights = world.get_resource::<LightBuffer3D>()?.bind_group_layout;
    let store = world.get_resource::<BindGroupStore>()?;
    Some([
        store.get_layout(camera).ok()?.clone(),
        store.get_layout(lights).ok()?.clone(),
    ])
}

/// Move the world's water on the GPU to the water's clock and keep the
/// frame drawing it.
pub(crate) fn update_gpu_water(world: &mut World) {
    let time = world
        .get_resource::<WaterSurfaces>()
        .map_or(0.0, |water| water.time());
    let mut surfaces = Vec::new();
    world.query_each::<(Entity, &WaterSurface, &GlobalTransform3D), Active, ()>(
        |(entity, authored, transform)| {
            surfaces.push((entity, authored.clone(), transform.position));
        },
    );
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(library) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    let view_layouts = view_layouts(world);
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let draws_water = {
        let fields = world.resource_mut::<WaterGpuFields>();
        if let Err(error) = fields.update(&gpu, &library, surfaces, time) {
            tracing::error!("water cascades failed: {error}");
        }
        if let Some(view_layouts) = &view_layouts {
            if let Err(error) = fields.prepare_pipeline(&gpu, &library, view_layouts, &settings) {
                tracing::error!("water surface pipeline failed: {error}");
            }
        }
        fields.surface_pipeline.is_some() && fields.drawn().next().is_some()
    };
    place_water_feature(world, draws_water);
}
