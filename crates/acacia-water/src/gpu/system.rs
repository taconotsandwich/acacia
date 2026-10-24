use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, Resource, World};
use acacia_gpu::api::{BindGroupLayout, CommandEncoderDescriptor, ComputePass, RenderPass};
use acacia_gpu::{BindGroupStore, GpuDevice, GpuDeviceId, GpuError};
use acacia_material::{CameraUniformBuffer, LightBuffer3D};
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use glam::Vec3;

use super::draw::{place_water_feature, SurfacePipeline};
use super::scene::ScenePipelines;
use super::surface::{surface_layout, SurfaceBinding};
use super::{GpuWaveField, WavePipelines};
use crate::{WaterSurface, WaterSurfaces};

/// The world's water on the GPU: each surface's cascades, kept moving with
/// the water's clock, and the pipelines that copy the scene and draw them.
#[derive(Default)]
pub(crate) struct WaterGpuFields {
    device: Option<GpuDeviceId>,
    pipelines: Option<WavePipelines>,
    surface_layout: Option<BindGroupLayout>,
    scene: Option<ScenePipelines>,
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
        if self.scene.is_none() {
            self.scene = Some(ScenePipelines::new(gpu, library)?);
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
        let (Some(layout), Some(scene)) = (&self.surface_layout, &self.scene) else {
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
            [camera, lights, layout, &scene.layout],
            settings,
        )?);
        Ok(())
    }

    /// Copy the colour named `scene` and the depth named `depth` for the
    /// water to read.
    pub(crate) fn copy_scene(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        scene: &str,
        depth: &str,
    ) -> Result<(), GpuError> {
        match &self.scene {
            Some(pipelines) => pipelines.copy(pass, resources, scene, depth),
            None => Ok(()),
        }
    }

    /// Draw the water into the view `world`'s camera uniforms describe.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        world: &World,
        resources: &RenderResources<'_>,
    ) {
        let (Some(pipeline), Some(scene)) = (&self.surface_pipeline, &self.scene) else {
            return;
        };
        let camera = world
            .get_resource::<CameraUniformBuffer>()
            .map(|camera| camera.bind_group);
        let lights = world
            .get_resource::<LightBuffer3D>()
            .zip(world.get_resource::<LightingGroup>())
            .and_then(|(lights, group)| {
                group
                    .create_bind_group(
                        resources.gpu,
                        resources.bind_groups,
                        LightingVariant::Lights,
                        &LightingSources {
                            lights: resources.buffers.get(lights.buffer).ok()?,
                            clusters: None,
                            shadows: Default::default(),
                            environment: None,
                            occlusion: None,
                            contact_mask: None,
                            atmosphere_transmittance: world
                                .get_resource::<acacia_light3d::AtmosphereTransmittance>()
                                .map(|value| *value)
                                .unwrap_or_default(),
                        },
                    )
                    .map_err(|error| tracing::error!("water lighting binding failed: {error}"))
                    .ok()
            });
        let (Some(camera), Some(lights)) = (camera, lights) else {
            return;
        };
        let (Ok(camera), Ok(lights)) = (
            resources.bind_groups.get_group(camera),
            resources.bind_groups.get_group(lights),
        ) else {
            return;
        };
        let scene = match scene.bind(resources) {
            Ok(scene) => scene,
            Err(error) => {
                tracing::error!("water scene binding failed: {error}");
                return;
            }
        };
        let surfaces: Vec<_> = self
            .fields
            .values()
            .map(|placed| &placed.binding.group)
            .collect();
        pipeline.draw(pass, [camera, lights, &scene], &surfaces);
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
        fields.surface_pipeline.is_some() && !fields.fields.is_empty()
    };
    place_water_feature(world, draws_water);
}
