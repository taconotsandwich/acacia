//! The scene atmosphere's lookup tables, built on the GPU in the frame graph
//! whenever its medium changes: the transmittance from each point to the top
//! of the atmosphere, and the luminance light scattered more than once adds.
//! From them each view that draws a sky builds the sky's luminance in every
//! direction, in its own graph.

mod gpu;
mod sky_view;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut, Resource, World};
use acacia_gpu::{GpuDevice, GpuDeviceId, TextureHandle, TextureStore};
use acacia_render::RenderGraph;
use acacia_render3d::EnvironmentPassBuilder;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::{Atmosphere, AtmosphereMedium};
pub(crate) use gpu::SKY_VIEW_SIZE;
use gpu::{LutGpu, LUT_FORMAT};
#[cfg(test)]
pub(crate) use gpu::{MULTISCATTERING_SIZE, TRANSMITTANCE_SIZE};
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
/// in the frames the scene's atmosphere changes, and the sky-view table in
/// the graph of each view that draws one.
pub(crate) struct AtmospherePasses;

impl EnvironmentPassBuilder for AtmospherePasses {
    fn build_frame(&self, graph: &mut RenderGraph, world: &World) {
        if let Some(build) = world
            .get_resource::<AtmosphereLuts>()
            .and_then(|luts| luts.pending())
        {
            build.add_passes(graph);
        }
    }

    fn build_view(&self, graph: &mut RenderGraph, world: &World) {
        let Some(gpu) = world
            .get_resource::<AtmosphereLuts>()
            .and_then(|luts| luts.sky_view())
        else {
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
}

/// Point the tables at the scene's atmosphere before the frame renders: the
/// enabled, valid [`Atmosphere`] on the lowest entity.
pub(crate) fn prepare_atmosphere_luts(
    atmospheres: Query<'_, (Entity, &Atmosphere), Active>,
    gpu: Option<Res<'_, GpuDevice>>,
    shaders: Option<Res<'_, ShaderVariantCache>>,
    textures: Option<ResMut<'_, TextureStore>>,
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
