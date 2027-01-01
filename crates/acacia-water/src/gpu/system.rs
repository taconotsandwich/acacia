use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::Entity;
use acacia_ecs::{Active, RenderLayers, Resource, TransformMotionResets, World, WorldTransform3D};
use acacia_gpu::api::{BindGroupLayout, CommandEncoderDescriptor, ComputePass, RenderPass};
use acacia_gpu::{BindGroupStore, GpuDevice, GpuDeviceId, GpuError};
use acacia_material::{CameraUniformBuffer, LightBuffer3D, LightingGroup, LightingSources, LightingVariant};
use acacia_render::{CurrentViewHistory, RenderResources, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use glam::Vec3;

use super::draw::{SurfacePipeline, add_water_feature};
use super::motion::WaterMotionState;
use super::scene::{CopyIds, SceneIds, ScenePipelines};
use super::surface::{SurfaceBinding, surface_layout};
use super::{GpuWaveField, WavePipelines};
use crate::{Water, WaterSurface};

/// The world's water on the GPU: each surface's cascades, kept moving with
/// the water's clock, and the pipelines that copy the scene and draw them.
#[derive(Default)]
pub(crate) struct WaterGpuFields {
    device: Option<GpuDeviceId>,
    pipelines: Option<WavePipelines>,
    surface_layout: Option<BindGroupLayout>,
    scene: Option<ScenePipelines>,
    surface_pipelines: Mutex<Vec<SurfacePipeline>>,
    frame: u64,
    fields: HashMap<Entity, PlacedField>,
    /// Whether the frame draws water, shared with the water pass.
    drawn: Arc<AtomicBool>,
}

impl Resource for WaterGpuFields {}

struct PlacedField {
    authored: WaterSurface,
    field: GpuWaveField,
    binding: SurfaceBinding,
    origin: Vec3,
    generation: u64,
}

impl WaterGpuFields {
    fn update(
        &mut self,
        world: &mut World,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        surfaces: Vec<(Entity, WaterSurface, Vec3, u32)>,
        time: f64,
        resets: &HashMap<Entity, Vec3>,
    ) -> Result<(), ShaderError> {
        let frame = self.frame.wrapping_add(1);
        if self.device != Some(gpu.id()) {
            *self = Self {
                device: Some(gpu.id()),
                drawn: Arc::clone(&self.drawn),
                ..Self::default()
            };
        }
        self.frame = frame;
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
        let mut ordered = Vec::with_capacity(surfaces.len());
        for (entity, authored, origin, layer_mask) in surfaces {
            let rebuild = self
                .fields
                .get(&entity)
                .is_none_or(|placed| !placed.authored.raises_the_same_waves_as(&authored));
            if rebuild {
                let field = GpuWaveField::new(
                    gpu,
                    pipelines,
                    &authored.wave_spectrum(),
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
                        origin,
                        generation: frame,
                    },
                );
            } else if let Some(placed) = self.fields.get_mut(&entity) {
                // The same waves: only the optics may have changed.
                placed.authored = authored;
            }
            ordered.push((entity, origin, layer_mask));
        }
        acacia_render::engine::profile_gpu_submission(world, gpu, |recorder| {
            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("water cascades"),
            });
            recorder.begin_pass(&mut encoder, "water_cascades");
            for (entity, origin, layer_mask) in ordered {
                let placed = self.fields.get_mut(&entity).expect("water field placed");
                placed.field.encode(&mut encoder, pipelines, time)?;
                let previous_origin = resets.get(&entity).copied().unwrap_or(placed.origin);
                placed
                    .binding
                    .write(&mut encoder, &placed.authored, origin, previous_origin, layer_mask);
                placed.origin = origin;
            }
            recorder.end_pass(&mut encoder);
            let submission = gpu.submit(encoder.finish())?;
            Ok((Some(submission), ()))
        })
    }

    /// Copy the scene colour and depth for the water to read.
    pub(crate) fn copy_scene(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        ids: CopyIds,
    ) -> Result<(), GpuError> {
        match &self.scene {
            Some(pipelines) => pipelines.copy(pass, resources, ids),
            None => Ok(()),
        }
    }

    /// Draw the water into the view `world`'s camera uniforms describe.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        motion: bool,
        scene_ids: SceneIds,
    ) {
        let (Some(layout), Some(scene)) = (&self.surface_layout, &self.scene) else {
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
                            diffusion_profiles: None,
                            contact_mask: None,
                            screen_reflections: None,
                            probe_volumes: None,
                            cloud_shadow: None,
                            cookie_atlas: None,
                            cookie_table: None,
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
        let Ok(camera) = resources.bind_groups.get_group(camera) else {
            return;
        };
        let scene = match scene.bind(resources, scene_ids) {
            Ok(scene) => scene,
            Err(error) => {
                tracing::error!("water scene binding failed: {error}");
                return;
            }
        };
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|value| *value)
            .unwrap_or_default();
        let Some(view_layouts) = view_layouts(world, resources.bind_groups) else {
            return;
        };
        let Some(library) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let mut pipelines = self.surface_pipelines.lock().unwrap_or_else(PoisonError::into_inner);
        let index = match pipelines
            .iter()
            .position(|pipeline| pipeline.draws_into(&settings, motion))
        {
            Some(index) => index,
            None => {
                let [camera_layout, lights_layout] = &view_layouts;
                let scene_layout = &self.scene.as_ref().expect("water scene exists").layout;
                match SurfacePipeline::new(
                    resources.gpu,
                    library.library(),
                    [camera_layout, lights_layout, layout, scene_layout],
                    &settings,
                    motion,
                ) {
                    Ok(pipeline) => pipelines.push(pipeline),
                    Err(error) if error.is_pipeline_not_ready() => return,
                    Err(error) => {
                        tracing::error!("water surface pipeline failed: {error}");
                        return;
                    }
                }
                pipelines.len() - 1
            }
        };
        let history = world.get_resource::<CurrentViewHistory>();
        let state = motion
            .then(|| {
                history
                    .as_ref()
                    .map(|history| history.state().get_or_default::<Mutex<WaterMotionState>>())
            })
            .flatten();
        let mut state = state
            .as_ref()
            .map(|state| state.lock().unwrap_or_else(PoisonError::into_inner));
        if let (Some(state), Some(history)) = (&mut state, &history) {
            state.prepare(
                self.frame,
                history.frame_index(),
                history.is_valid(),
                self.fields.iter().map(|(&entity, placed)| (entity, placed.generation)),
            );
        }
        let surfaces: Vec<_> = self
            .fields
            .iter()
            .map(|(&entity, placed)| {
                (
                    &placed.binding.group,
                    state.as_ref().is_some_and(|state| state.contains(entity)),
                )
            })
            .collect();
        pipelines[index].draw(pass, [camera, &lights, &scene], &surfaces);
    }
}

/// The layouts the water reads the view's camera and lights by.
fn view_layouts(world: &World, store: &BindGroupStore) -> Option<[BindGroupLayout; 2]> {
    let camera = world.get_resource::<CameraUniformBuffer>()?.layout;
    let lights = world.get_resource::<LightingGroup>()?.layouts.lights;
    Some([
        store.get_layout(camera).ok()?.clone(),
        store.get_layout(lights).ok()?.clone(),
    ])
}

/// The render layers a water surface carries: the entity's, or the default layer.
pub(super) fn surface_layer_mask(world: &World, entity: Entity) -> u32 {
    world
        .get_component::<RenderLayers>(entity)
        .map_or(RenderLayers::DEFAULT, |layers| *layers)
        .0
}

/// Move the world's water on the GPU to the water's clock, and draw it in
/// the frame while there is water to draw.
pub(crate) fn update_gpu_water(world: &mut World) {
    let time = world.get_resource::<Water>().map_or(0.0, |water| water.time());
    let mut surfaces = Vec::new();
    world.query_each::<(Entity, &WaterSurface, &WorldTransform3D), Active, ()>(|(entity, authored, transform)| {
        surfaces.push((
            entity,
            authored.clone(),
            transform.position().to_glam(),
            RenderLayers::DEFAULT.0,
        ));
    });
    for (entity, _, _, layer_mask) in &mut surfaces {
        *layer_mask = surface_layer_mask(world, *entity);
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(library) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    let have_view_layouts = world
        .get_resource::<BindGroupStore>()
        .is_some_and(|store| view_layouts(world, &store).is_some());
    if have_view_layouts {
        world.begin_transform_motion_frame();
    }
    let resets = world
        .get_resource::<TransformMotionResets>()
        .map(|resets| {
            resets
                .iter()
                .map(|(entity, pose)| (entity, pose.w_axis.truncate()))
                .collect()
        })
        .unwrap_or_default();
    let drawn = world
        .resource_scope::<WaterGpuFields, _>(|world, mut fields| {
            if let Err(error) = fields.update(world, &gpu, &library, surfaces, time, &resets) {
                tracing::error!("water cascades failed: {error}");
            }
            let draws_water = fields.surface_layout.is_some() && fields.scene.is_some() && !fields.fields.is_empty();
            fields.drawn.store(draws_water, Ordering::Relaxed);
            Arc::clone(&fields.drawn)
        })
        .expect("WaterGpuFields resource is registered");
    add_water_feature(world, &drawn);
}

#[cfg(test)]
#[path = "../tests/gpu/system/mod.rs"]
mod tests;
