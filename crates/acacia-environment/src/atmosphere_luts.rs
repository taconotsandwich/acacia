//! The scene atmosphere's lookup tables, built on the GPU in the frame graph
//! whenever its medium changes: the transmittance from each point to the top
//! of the atmosphere, and the luminance light scattered more than once adds.
//! From them each view that draws a sky builds the sky's luminance in every
//! direction, in its own graph, and draws its physical sky behind its scene,
//! and the environment capture lights the scene with the same sky.

mod aerial;
mod gpu;
mod sky;
mod sky_view;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::Entity;
use acacia_ecs::{Active, Resource, World};
use acacia_gpu::api::BindGroupLayout;
use acacia_gpu::{BindGroupStore, GpuDevice, GpuDeviceId, TextureHandle, TextureStore};
use acacia_material::CameraUniformBuffer;
use acacia_render::{RenderGraph, RenderTargetSettings};
use acacia_render3d::{
    AuthoredSkyCubemap, CloudQuality, EnvironmentPassBuilder, SkyEnvironmentUpdate,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::{Atmosphere, AtmosphereMedium};
use gpu::LUT_FORMAT;
pub(crate) use gpu::LutGpu;
pub(crate) use gpu::SKY_VIEW_SIZE;
#[cfg(test)]
pub(crate) use gpu::{MULTISCATTERING_SIZE, TRANSMITTANCE_SIZE};
use sky::SkyGpu;
pub(crate) use sky_view::GpuSkyView;
pub(crate) use sky_view::{GpuSkyLight, atmosphere_light_slots, atmosphere_lights};

/// The frame graph's names for the tables.
pub(crate) const TRANSMITTANCE_LUT: &str = "atmosphere_transmittance_lut";
pub(crate) const MULTISCATTERING_LUT: &str = "atmosphere_multiscattering_lut";
/// The view graph's name for the sky-view table.
pub(crate) const SKY_VIEW_LUT: &str = "atmosphere_sky_view_lut";

/// One cached table pair. The capture and output caches use the same builder.
#[derive(Default)]
struct LutTables {
    gpu: Option<Arc<LutGpu>>,
    medium: Option<AtmosphereMedium>,
    generation: u64,
    built: Arc<AtomicU64>,
}

/// The authored atmosphere, stable capture tables and bounded output cache.
#[derive(Default)]
pub(crate) struct AtmosphereLuts {
    device: Option<GpuDeviceId>,
    tables: LutTables,
    output: LutTables,
    output_tables: bool,
    scene: Option<Atmosphere>,
    capture_scene: Option<Atmosphere>,
    view_scene: Option<Atmosphere>,
    view: Option<GpuSkyView>,
    sky: Option<Arc<SkyGpu>>,
}

impl Resource for AtmosphereLuts {}

impl LutTables {
    fn prepare(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        textures: &mut TextureStore,
        medium: AtmosphereMedium,
    ) -> Result<(), ShaderError> {
        if self.gpu.is_none() {
            self.gpu = Some(Arc::new(LutGpu::new(gpu, library, textures)?));
        }
        if self.medium != Some(medium) {
            self.gpu
                .as_ref()
                .expect("atmosphere tables made")
                .write(gpu, &medium)?;
            self.medium = Some(medium);
            self.generation += 1;
        }
        Ok(())
    }

    fn pending(&self) -> Option<LutBuild> {
        let gpu = self.gpu.as_ref()?;
        (self.built.load(Ordering::Acquire) != self.generation).then(|| LutBuild {
            gpu: Arc::clone(gpu),
            generation: self.generation,
            built: Arc::clone(&self.built),
        })
    }
}

/// One build of the tables, for the frame graph to run.
struct LutBuild {
    gpu: Arc<LutGpu>,
    generation: u64,
    built: Arc<AtomicU64>,
}

impl AtmosphereLuts {
    fn prepare(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        textures: &mut TextureStore,
        scene: Option<Atmosphere>,
        capture_scene: Option<Atmosphere>,
    ) -> Result<(), ShaderError> {
        if self.device != Some(gpu.id()) {
            *self = Self {
                device: Some(gpu.id()),
                ..Default::default()
            };
        }
        self.scene = scene;
        self.capture_scene = capture_scene;
        if let Some(scene) = &self.capture_scene {
            self.tables
                .prepare(gpu, library, textures, scene.medium())?;
        }
        Ok(())
    }

    fn current_gpu(&self) -> Option<Arc<LutGpu>> {
        if self.output_tables {
            self.output.gpu.clone()
        } else {
            self.tables.gpu.clone()
        }
    }

    fn build_output_tables(&self, graph: &mut RenderGraph) {
        if self.output_tables && !graph.has_resource(TRANSMITTANCE_LUT) {
            if let Some(build) = self.output.pending() {
                build.add_passes(graph);
            }
        }
    }

    /// Build the physical sky's pipeline for the targets of `settings`,
    /// reading the camera by `camera`, unless it is built for them. Nothing
    /// is built before the scene has an atmosphere to draw.
    fn prepare_sky(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        camera: &BindGroupLayout,
        settings: &RenderTargetSettings,
    ) -> Result<(), ShaderError> {
        if self.scene.is_none()
            || self
                .sky
                .as_ref()
                .is_some_and(|sky| sky.draws_into(settings))
        {
            return Ok(());
        }
        self.sky = Some(Arc::new(SkyGpu::new(gpu, library, camera, settings)?));
        Ok(())
    }

    /// The build the tables wait for, if the scene has an atmosphere they
    /// do not hold yet.
    fn pending(&self) -> Option<LutBuild> {
        self.capture_scene.as_ref()?;
        self.tables.pending()
    }

    /// The tables for the view being rendered to build its sky-view table
    /// from, if it draws one under the scene's atmosphere.
    fn sky_view(&self) -> Option<Arc<LutGpu>> {
        if self.view.is_none() || self.view_scene.is_none() {
            return None;
        }
        self.current_gpu()
    }

    /// The tables and the pipeline the view being rendered draws its
    /// physical sky with, if it builds a sky-view table and the pipeline
    /// draws into the targets of `settings`.
    fn sky(&self, settings: &RenderTargetSettings) -> Option<(Arc<LutGpu>, Arc<SkyGpu>)> {
        let lut = self.sky_view()?;
        let sky = self.sky.clone().filter(|sky| sky.draws_into(settings))?;
        Some((lut, sky))
    }

    /// The tables, the view the environment the scene is lit by is captured
    /// from and the generation of the medium the tables are asked to hold,
    /// if the scene has an atmosphere and the tables are made.
    pub(crate) fn capture(&self, world: &World) -> Option<(Arc<LutGpu>, GpuSkyView, u64)> {
        let gpu = self.tables.gpu.as_ref()?;
        let view = sky_view::capture_view(world, self.capture_scene.as_ref()?)?;
        Some((Arc::clone(gpu), view, self.tables.generation))
    }

    /// The transmittance and multi-scattering textures, once made.
    #[cfg(test)]
    pub(crate) fn textures(&self) -> Option<[TextureHandle; 2]> {
        let gpu = self.tables.gpu.as_ref()?;
        Some([gpu.transmittance, gpu.multiscattering])
    }

    /// The sky-view inputs of the view being rendered.
    #[cfg(test)]
    pub(crate) fn view(&self) -> Option<GpuSkyView> {
        self.view
    }
}

impl LutBuild {
    fn add_passes(self, graph: &mut RenderGraph) {
        let handles: [(&str, TextureHandle); 2] = [
            (TRANSMITTANCE_LUT, self.gpu.transmittance),
            (MULTISCATTERING_LUT, self.gpu.multiscattering),
        ];
        for (name, handle) in handles {
            graph.import_texture(name, handle);
        }
        let transmittance = Arc::clone(&self.gpu);
        graph.add_pass("atmosphere_transmittance", |b| {
            b.write_to(TRANSMITTANCE_LUT);
            b.set_execute(move |context, _| transmittance.draw_transmittance(context.pass()));
        });
        graph.add_pass("atmosphere_multiscattering", |b| {
            b.read(TRANSMITTANCE_LUT);
            b.write_to(MULTISCATTERING_LUT);
            b.set_execute(move |context, _| {
                self.gpu.draw_multiscattering(context.pass());
                self.built.store(self.generation, Ordering::Release);
            });
        });
    }
}

/// Builds the tables in the frame graph of each pipeline that draws a sky,
/// in the frames the scene's atmosphere changes, then the capture of the
/// environment the scene is lit by; and the sky-view table and the physical
/// sky in the graph of each view that draws one.
pub(crate) struct AtmospherePasses;

impl EnvironmentPassBuilder for AtmospherePasses {
    fn prepare_frame(&self, world: &mut World) -> Result<(), String> {
        crate::cloud_shadows::prepare_frame(world)
    }

    fn build_frame(&self, graph: &mut RenderGraph, world: &World, update: SkyEnvironmentUpdate) {
        crate::cloud_shadows::build_frame(graph, world);
        if let Some(build) = world
            .get_resource::<AtmosphereLuts>()
            .and_then(|luts| luts.pending())
        {
            build.add_passes(graph);
        }
        crate::environment_capture::add_capture(graph, world, update);
    }

    fn build_clouds(&self, graph: &mut RenderGraph, world: &World, quality: CloudQuality) {
        crate::cloud_render::build_march(graph, world, quality);
    }

    fn composite_clouds(&self, graph: &mut RenderGraph, world: &World) {
        crate::cloud_render::build_composite(graph, world);
    }

    fn build_aerial(&self, graph: &mut RenderGraph, world: &World, slices: u32) -> bool {
        aerial::build(graph, world, slices)
    }

    /// The sky-view table, for a view whose sky is the atmosphere's: the
    /// sky is the table's one reader, and the graph refuses a pass whose
    /// result nothing reads.
    fn build_view(&self, graph: &mut RenderGraph, world: &World) {
        let Some((gpu, _, _)) = atmosphere_sky(world) else {
            return;
        };
        world
            .resource::<AtmosphereLuts>()
            .build_output_tables(graph);
        graph.add_pass("atmosphere_sky_view", |b| {
            for table in [TRANSMITTANCE_LUT, MULTISCATTERING_LUT] {
                if b.has_resource(table) {
                    b.read(table);
                }
            }
            b.write_color_fixed(
                SKY_VIEW_LUT,
                LUT_FORMAT,
                SKY_VIEW_SIZE.width,
                SKY_VIEW_SIZE.height,
            );
            b.set_execute(move |context, _| gpu.draw_sky_view(context.pass()));
        });
    }

    fn build_sky(&self, graph: &mut RenderGraph, world: &World) -> bool {
        let Some((lut, sky, settings)) = atmosphere_sky(world) else {
            return false;
        };
        let scene = graph.scene_color().to_owned();
        graph.add_pass("sky", |b| {
            b.read(SKY_VIEW_LUT);
            // Depth tested against the scene, which it lies behind.
            b.read_depth("depth");
            b.write_color(&scene, settings.hdr_format);
            b.set_execute_with_world(move |context, world, resources| {
                if let Err(error) = sky.draw(context.pass(), world, &lut, resources) {
                    tracing::error!("Physical sky failed: {error}");
                }
            });
        });
        true
    }
}

/// The tables and the pipeline the view being rendered draws the scene's
/// atmosphere as its sky with, and the targets it draws into. The
/// atmosphere is the sky unless the scene authors a cubemap sky, which is
/// then the sky drawn while the atmosphere goes on lighting the scene.
fn atmosphere_sky(world: &World) -> Option<(Arc<LutGpu>, Arc<SkyGpu>, RenderTargetSettings)> {
    if world
        .get_resource::<AuthoredSkyCubemap>()
        .is_some_and(|authored| authored.0.is_some())
    {
        return None;
    }
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let (lut, sky) = world.get_resource::<AtmosphereLuts>()?.sky(&settings)?;
    Some((lut, sky, settings))
}

/// Prepare the capture at its stable world origin, independent of view order.
pub(crate) fn prepare_atmosphere_luts(world: &mut World) {
    let mut selected: Option<(Entity, Atmosphere)> = None;
    world.query_each::<(Entity, &Atmosphere), Active, ()>(|(entity, atmosphere)| {
        if atmosphere.validate().is_ok()
            && selected.as_ref().is_none_or(|(lowest, _)| entity < *lowest)
        {
            selected = Some((entity, atmosphere.clone()));
        }
    });
    let scene = selected.map(|(_, scene)| scene);
    let capture_scene = scene.as_ref().and_then(|scene| {
        crate::atmosphere_zone::at_point(world, scene, glam::Vec3::ZERO, u32::MAX)
    });
    let Some(mut luts) = world.remove_resource::<AtmosphereLuts>() else {
        return;
    };
    if let Some(mut textures) = world.remove_resource::<TextureStore>() {
        if let (Some(gpu), Some(shaders)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
        ) {
            if let Err(error) =
                luts.prepare(&gpu, shaders.library(), &mut textures, scene, capture_scene)
            {
                tracing::warn!("Atmosphere lookup tables failed: {error}");
            }
        }
        world.insert_resource(textures);
    }
    prepare_sky_pipeline(world, &mut luts);
    world.insert_resource(luts);
}

fn prepare_sky_pipeline(world: &World, luts: &mut AtmosphereLuts) {
    let (Some(gpu), Some(shaders), Some(camera), Some(groups)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<ShaderVariantCache>(),
        world.get_resource::<CameraUniformBuffer>(),
        world.get_resource::<BindGroupStore>(),
    ) else {
        return;
    };
    let Ok(layout) = groups.get_layout(camera.layout) else {
        return;
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    if let Err(error) = luts.prepare_sky(&gpu, shaders.library(), layout, &settings) {
        tracing::warn!("Physical sky pipeline failed: {error}");
    }
}

/// Resolve and prepare only the next output, retaining the capture's tables.
pub(crate) fn prepare_sky_view(world: &mut World) {
    let Some(mut luts) = world.remove_resource::<AtmosphereLuts>() else {
        return;
    };
    luts.view = None;
    luts.view_scene = luts
        .scene
        .as_ref()
        .and_then(|scene| crate::atmosphere_zone::for_view(world, scene));
    let medium = luts.view_scene.as_ref().map(Atmosphere::medium);
    luts.output_tables = medium.is_some() && medium != luts.tables.medium;
    if let Some(mut textures) = world.remove_resource::<TextureStore>() {
        if let (Some(gpu), Some(shaders), Some(medium)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
            medium,
        ) {
            let prepared = !luts.output_tables
                || luts
                    .output
                    .prepare(&gpu, shaders.library(), &mut textures, medium)
                    .map_err(|error| tracing::warn!("View atmosphere tables failed: {error}"))
                    .is_ok();
            if prepared {
                if let (Some(lut), Some(view)) = (
                    luts.current_gpu(),
                    luts.view_scene
                        .as_ref()
                        .and_then(|scene| sky_view::sky_view(world, scene)),
                ) {
                    match lut.write_view(&gpu, &view) {
                        Ok(()) => luts.view = Some(view),
                        Err(error) => tracing::warn!("Atmosphere sky view failed: {error}"),
                    }
                }
            }
        }
        world.insert_resource(textures);
    }
    prepare_sky_pipeline(world, &mut luts);
    world.insert_resource(luts);
}

/// Resolve sunlight at the current camera, independently of whether the
/// camera draws the sky. Reusing the CPU atmosphere model avoids readback
/// and keeps the frame's shared lights in their authored units.
pub(crate) fn prepare_atmosphere_lighting(world: &mut World) {
    let transmission = world
        .get_resource::<AtmosphereLuts>()
        .and_then(|luts| {
            let scene = crate::atmosphere_zone::for_view(world, luts.scene.as_ref()?)?;
            let view = sky_view::sky_view(world, &scene)?;
            let medium = scene.medium();
            Some(acacia_light3d::AtmosphereTransmittance {
                lights: view.lights.map(|light| {
                    medium
                        .transmittance_to_top(view.radius, light.direction().y)
                        .extend(0.0)
                        .to_array()
                }),
            })
        })
        .unwrap_or_default();
    world.insert_resource(transmission);
}

#[cfg(test)]
#[path = "tests/atmosphere_lighting.rs"]
mod lighting_tests;

pub(crate) fn scene_atmosphere(world: &World) -> Option<Atmosphere> {
    world.get_resource::<AtmosphereLuts>()?.scene.clone()
}
