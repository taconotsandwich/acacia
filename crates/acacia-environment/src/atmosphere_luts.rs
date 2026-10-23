//! The scene atmosphere's lookup tables, built on the GPU in the frame graph
//! whenever its medium changes: the transmittance from each point to the top
//! of the atmosphere, and the luminance light scattered more than once adds.
//! From them each view that draws a sky builds the sky's luminance in every
//! direction, in its own graph, and draws its physical sky behind its scene,
//! and the environment capture lights the scene with the same sky.

mod aerial;
pub(crate) mod apply;
mod gpu;
mod sky;
mod sky_view;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut, Resource, World};
use acacia_gpu::api::BindGroupLayout;
use acacia_gpu::{BindGroupStore, GpuDevice, GpuDeviceId, TextureHandle, TextureStore};
use acacia_material::CameraUniformBuffer;
use acacia_render::{RenderGraph, RenderTargetSettings};
use acacia_render3d::{AuthoredSkyCubemap, EnvironmentPassBuilder, SkyEnvironmentUpdate};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::{Atmosphere, AtmosphereMedium};
pub(crate) use gpu::LutGpu;
use gpu::LUT_FORMAT;
pub(crate) use gpu::SKY_VIEW_SIZE;
#[cfg(test)]
pub(crate) use gpu::{MULTISCATTERING_SIZE, TRANSMITTANCE_SIZE};
use sky::SkyGpu;
#[cfg(test)]
pub(crate) use sky_view::GpuSkyLight;
pub(crate) use sky_view::GpuSkyView;

/// The frame graph's names for the tables.
pub(crate) const TRANSMITTANCE_LUT: &str = "atmosphere_transmittance_lut";
pub(crate) const MULTISCATTERING_LUT: &str = "atmosphere_multiscattering_lut";
/// The view graph's name for the sky-view table.
pub(crate) const SKY_VIEW_LUT: &str = "atmosphere_sky_view_lut";

/// The tables on the GPU and the medium they were last asked to hold.
#[derive(Default)]
pub(crate) struct AtmosphereLuts {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<LutGpu>>,
    /// The medium the tables hold, or are being built to hold.
    medium: Option<AtmosphereMedium>,
    /// The scene's atmosphere this frame.
    scene: Option<Atmosphere>,
    /// The sky-view inputs of the view being rendered, if it draws one.
    view: Option<GpuSkyView>,
    /// The physical sky's pipeline, for the targets it was last built for.
    sky: Option<Arc<SkyGpu>>,
    /// Counts the media the tables were asked to hold.
    generation: u64,
    /// The generation the tables hold, stored by the frame graph pass that
    /// finishes them.
    built: Arc<AtomicU64>,
}

impl Resource for AtmosphereLuts {}

/// One build of the tables, for the frame graph to run.
struct LutBuild {
    gpu: Arc<LutGpu>,
    generation: u64,
    built: Arc<AtomicU64>,
}

impl AtmosphereLuts {
    /// Make the tables hold the medium of `scene`, the scene's atmosphere,
    /// if it has one. The textures and pipelines are made for the first
    /// medium on each device; a new device starts over, and the old device's
    /// textures go with its store.
    fn prepare(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        textures: &mut TextureStore,
        scene: Option<Atmosphere>,
    ) -> Result<(), ShaderError> {
        if self.device != Some(gpu.id()) {
            *self = Self {
                device: Some(gpu.id()),
                ..Self::default()
            };
        }
        let medium = scene.as_ref().map(Atmosphere::medium);
        self.scene = scene;
        let Some(medium) = medium else {
            return Ok(());
        };
        if self.gpu.is_none() {
            self.gpu = Some(Arc::new(LutGpu::new(gpu, library, textures)?));
        }
        let lut = self.gpu.as_ref().expect("atmosphere tables made");
        if self.medium != Some(medium) {
            lut.write(gpu, &medium)?;
            self.medium = Some(medium);
            self.generation += 1;
        }
        Ok(())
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
        let gpu = self.gpu.as_ref().filter(|_| self.scene.is_some())?;
        (self.built.load(Ordering::Acquire) != self.generation).then(|| LutBuild {
            gpu: Arc::clone(gpu),
            generation: self.generation,
            built: Arc::clone(&self.built),
        })
    }

    /// The tables for the view being rendered to build its sky-view table
    /// from, if it draws one under the scene's atmosphere.
    fn sky_view(&self) -> Option<Arc<LutGpu>> {
        if self.view.is_none() || self.scene.is_none() {
            return None;
        }
        self.gpu.clone()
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
        let gpu = self.gpu.as_ref()?;
        let view = sky_view::capture_view(world, self.scene.as_ref()?)?;
        Some((Arc::clone(gpu), view, self.generation))
    }

    /// The transmittance and multi-scattering textures, once made.
    #[cfg(test)]
    pub(crate) fn textures(&self) -> Option<[TextureHandle; 2]> {
        let gpu = self.gpu.as_ref()?;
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
    fn build_frame(&self, graph: &mut RenderGraph, world: &World, update: SkyEnvironmentUpdate) {
        if let Some(build) = world
            .get_resource::<AtmosphereLuts>()
            .and_then(|luts| luts.pending())
        {
            build.add_passes(graph);
        }
        crate::environment_capture::add_capture(graph, world, update);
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
        graph.add_pass("atmosphere_sky_view", |b| {
            b.write_color_fixed(
                SKY_VIEW_LUT,
                LUT_FORMAT,
                SKY_VIEW_SIZE.width,
                SKY_VIEW_SIZE.height,
            );
            b.set_execute(move |context, _| gpu.draw_sky_view(context.pass()));
        });
    }

    fn build_atmosphere(&self, graph: &mut RenderGraph, world: &World, slices: u32) {
        apply::build(graph, world, slices);
    }

    fn build_sky(&self, graph: &mut RenderGraph, world: &World) -> bool {
        let Some((lut, sky, settings)) = atmosphere_sky(world) else {
            return false;
        };
        graph.add_pass("sky", |b| {
            b.read(SKY_VIEW_LUT);
            // Depth tested against the scene, which it lies behind.
            b.read_depth("depth");
            b.write_color("hdr", settings.hdr_format);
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

/// The camera uniforms the views are drawn with and the targets they draw
/// into.
type ViewTargets<'w> = (
    Option<Res<'w, CameraUniformBuffer>>,
    Option<Res<'w, BindGroupStore>>,
    Option<Res<'w, RenderTargetSettings>>,
);

/// Point the tables at the scene's atmosphere before the frame renders: the
/// enabled, valid [`Atmosphere`] on the lowest entity. The physical sky's
/// pipeline follows the views' targets.
pub(crate) fn prepare_atmosphere_luts(
    atmospheres: Query<'_, (Entity, &Atmosphere), Active>,
    gpu: Option<Res<'_, GpuDevice>>,
    shaders: Option<Res<'_, ShaderVariantCache>>,
    textures: Option<ResMut<'_, TextureStore>>,
    (camera, bind_groups, settings): ViewTargets<'_>,
    mut luts: ResMut<'_, AtmosphereLuts>,
) {
    let (Some(gpu), Some(shaders), Some(mut textures)) = (gpu, shaders, textures) else {
        return;
    };
    let scene = atmospheres
        .iter()
        .filter(|(_, atmosphere)| atmosphere.validate().is_ok())
        .min_by_key(|(entity, _)| *entity)
        .map(|(_, atmosphere)| atmosphere.clone());
    if let Err(error) = luts.prepare(&gpu, shaders.library(), &mut textures, scene) {
        tracing::warn!("Atmosphere lookup tables failed: {error}");
    }
    let camera = camera
        .zip(bind_groups)
        .and_then(|(camera, groups)| groups.get_layout(camera.layout).ok().cloned());
    if let Some(camera) = camera {
        let settings = settings.map(|settings| *settings).unwrap_or_default();
        if let Err(error) = luts.prepare_sky(&gpu, shaders.library(), &camera, &settings) {
            tracing::warn!("Physical sky pipeline failed: {error}");
        }
    }
}

/// Write the sky-view inputs of the view about to be rendered, from its
/// camera and the scene's atmosphere lights. A view without a camera in the
/// world, or a scene without an atmosphere, builds no sky-view table.
pub(crate) fn prepare_sky_view(world: &mut World) {
    let view = write_sky_view(world);
    if let Some(luts) = world.get_resource_mut::<AtmosphereLuts>() {
        luts.view = view;
    }
}

/// The sky-view inputs of the view about to be rendered, written for its
/// graph to read.
fn write_sky_view(world: &World) -> Option<GpuSkyView> {
    let luts = world.get_resource::<AtmosphereLuts>()?;
    let lut = luts.gpu.as_ref()?;
    let view = sky_view::sky_view(world, luts.scene.as_ref()?)?;
    let gpu = world.get_resource::<GpuDevice>()?;
    match lut.write_view(&gpu, &view) {
        Ok(()) => Some(view),
        Err(error) => {
            tracing::warn!("Atmosphere sky view failed: {error}");
            None
        }
    }
}

/// Resolve sunlight at the current camera, independently of whether the
/// camera draws the sky. Reusing the CPU atmosphere model avoids readback
/// and keeps the frame's shared lights in their authored units.
pub(crate) fn prepare_atmosphere_lighting(world: &mut World) {
    let transmission = world
        .get_resource::<AtmosphereLuts>()
        .and_then(|luts| {
            let scene = luts.scene.as_ref()?;
            let view = sky_view::sky_view(world, scene)?;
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
