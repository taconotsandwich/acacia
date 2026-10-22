//! The scene atmosphere's lookup tables, built on the GPU in the frame graph
//! whenever its medium changes: the transmittance from each point to the top
//! of the atmosphere, and the luminance light scattered more than once adds.

mod gpu;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut, Resource, World};
use acacia_gpu::{GpuDevice, GpuDeviceId, TextureHandle, TextureStore};
use acacia_render::RenderGraph;
use acacia_render3d::EnvironmentPassBuilder;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::{Atmosphere, AtmosphereMedium};
use gpu::LutGpu;
#[cfg(test)]
pub(crate) use gpu::{MULTISCATTERING_SIZE, TRANSMITTANCE_SIZE};

/// The frame graph's names for the tables.
pub(crate) const TRANSMITTANCE_LUT: &str = "atmosphere_transmittance_lut";
pub(crate) const MULTISCATTERING_LUT: &str = "atmosphere_multiscattering_lut";

/// The tables on the GPU and the medium they were last asked to hold.
#[derive(Default)]
pub(crate) struct AtmosphereLuts {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<LutGpu>>,
    /// The medium the tables hold, or are being built to hold.
    medium: Option<AtmosphereMedium>,
    /// Whether the scene has an atmosphere this frame.
    active: bool,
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
    /// Make the tables hold `medium`, the scene's atmosphere, if it has one.
    /// The textures and pipelines are made for the first medium on each
    /// device; a new device starts over, and the old device's textures go
    /// with its store.
    fn prepare(
        &mut self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        textures: &mut TextureStore,
        medium: Option<AtmosphereMedium>,
    ) -> Result<(), ShaderError> {
        if self.device != Some(gpu.id()) {
            *self = Self {
                device: Some(gpu.id()),
                ..Self::default()
            };
        }
        self.active = medium.is_some();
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
        let gpu = self.gpu.as_ref().filter(|_| self.active)?;
        (self.built.load(Ordering::Acquire) != self.generation).then(|| LutBuild {
            gpu: Arc::clone(gpu),
            generation: self.generation,
            built: Arc::clone(&self.built),
        })
    }

    /// The transmittance and multi-scattering textures, once made.
    #[cfg(test)]
    pub(crate) fn textures(&self) -> Option<[TextureHandle; 2]> {
        let gpu = self.gpu.as_ref()?;
        Some([gpu.transmittance, gpu.multiscattering])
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
/// in the frames the scene's atmosphere changes.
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
    let medium = atmospheres
        .iter()
        .filter(|(_, atmosphere)| atmosphere.validate().is_ok())
        .min_by_key(|(entity, _)| *entity)
        .map(|(_, atmosphere)| atmosphere.medium());
    if let Err(error) = luts.prepare(&gpu, shaders.library(), &mut textures, medium) {
        tracing::warn!("Atmosphere lookup tables failed: {error}");
    }
}
