//! The environment the scene is lit by: the sky drawn behind it, captured
//! into a cube in the frame graph and filtered there into the image-based
//! lighting the scene's materials read, an [`IblPrefilteredEnv`]. Its
//! irradiance is projected to spherical harmonics there too, which the
//! [`EnvironmentLighting`] holds with the cube.
//!
//! The sky captured is the one drawn: the scene's atmosphere unless the
//! scene authors a cubemap sky, and otherwise the enabled, loaded skybox. A
//! pipeline that draws a sky captures it again when it changes, or every
//! frame when it asks to; the textures are made once for a device and each
//! capture updates them in place.

mod clouds;
mod gpu;
mod sh;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_ecs::{Resource, World};
use acacia_gpu::api::{BindGroup, Texture, TextureViewDescriptor, TextureViewDimension};
use acacia_gpu::{GpuDevice, GpuDeviceId, TextureHandle, TextureStore};
use acacia_light3d::{EnvironmentLighting, IblPrefilteredEnv};
use acacia_render::RenderGraph;
use acacia_render3d::skybox::Skybox;
use acacia_render3d::{AuthoredSkyCubemap, SkyEnvironmentUpdate};
use acacia_shader::{ShaderError, ShaderVariantCache};

use crate::atmosphere_luts::{
    AtmosphereLuts, GpuSkyView, LutGpu, MULTISCATTERING_LUT, TRANSMITTANCE_LUT,
};
use crate::cloud_render::{CloudField, CloudKey};
use gpu::{CAPTURE_SIZE, CaptureGpu, CaptureKind, GpuCubemapCapture};

/// The capture's state on the GPU and what it was last asked to hold.
#[derive(Default)]
pub(crate) struct EnvironmentCapture {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<CaptureGpu>>,
    /// The sky the source group reads, and the group.
    bound: Option<(Bound, BindGroup)>,
    clouds: Option<BindGroup>,
    /// What the capture's uniforms hold.
    written: Option<CaptureKey>,
    /// Whether the scene has a sky to capture this frame.
    active: bool,
    /// The captures the world's lighting has held, while the world holds the
    /// capture's.
    inserted: Option<u64>,
    /// What the cube holds, stored by the pass that captures it.
    captured: Arc<Mutex<Option<CaptureKey>>>,
    /// Counts the captures the frame graph ran.
    count: Arc<AtomicU64>,
}

impl Resource for EnvironmentCapture {}

/// What one capture holds: the medium the atmosphere's tables hold and the
/// view it is seen from, or a cubemap with its rotation and luminance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SkyKey {
    Black,
    Atmosphere {
        generation: u64,
        view: GpuSkyView,
    },
    Cubemap {
        handle: TextureHandle,
        rotation: f32,
        luminance: f32,
    },
}

#[derive(Clone)]
struct CaptureKey {
    sky: SkyKey,
    clouds: Option<(CloudKey, Arc<[Texture; 2]>)>,
}

impl PartialEq for CaptureKey {
    fn eq(&self, other: &Self) -> bool {
        self.sky == other.sky
            && match (&self.clouds, &other.clouds) {
                (None, None) => true,
                (Some((left, left_noise)), Some((right, right_noise))) => {
                    left == right && Arc::ptr_eq(left_noise, right_noise)
                }
                _ => false,
            }
    }
}

/// The sky a source group was made for.
enum Bound {
    Atmosphere(Arc<LutGpu>),
    Cubemap(TextureHandle),
    Black,
}

/// The sky captured this frame.
enum Source {
    Black,
    Atmosphere {
        tables: Arc<LutGpu>,
        view: GpuSkyView,
        generation: u64,
    },
    Cubemap {
        handle: TextureHandle,
        rotation: f32,
        luminance: f32,
    },
}

/// What becomes of the world's image-based lighting this frame.
#[derive(Default)]
struct Lighting {
    /// The capture's targets to insert, once a capture ran.
    insert: Option<IblPrefilteredEnv>,
    /// The sky's lighting to insert, after each capture.
    environment: Option<EnvironmentLighting>,
    /// Whether to take the capture's targets out of the world.
    remove: bool,
}

/// One capture, for the frame graph to run.
pub(crate) struct CaptureRun {
    gpu: Arc<CaptureGpu>,
    kind: CaptureKind,
    group: BindGroup,
    clouds: Option<BindGroup>,
    key: CaptureKey,
    captured: Arc<Mutex<Option<CaptureKey>>>,
    count: Arc<AtomicU64>,
}

impl EnvironmentCapture {
    /// Point the capture at the sky of `world` and write its uniforms when
    /// that sky changes, saying in `lighting` what becomes of the world's
    /// lighting. The GPU state is made for the first sky on each device; a
    /// new device starts over, and the old device's targets leave the world.
    fn prepare(
        &mut self,
        world: &World,
        lighting: &mut Lighting,
        clouds: Option<CloudField>,
    ) -> Result<(), ShaderError> {
        let (Some(gpu), Some(shaders), Some(textures)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
            world.get_resource::<TextureStore>(),
        ) else {
            return Ok(());
        };
        if self.device != Some(gpu.id()) {
            lighting.remove = self.inserted.is_some();
            *self = Self {
                device: Some(gpu.id()),
                ..Self::default()
            };
        }
        let source = source(world, &textures).or_else(|| clouds.as_ref().map(|_| Source::Black));
        self.active = source.is_some();
        let Some(source) = source else {
            lighting.remove |= self.inserted.take().is_some();
            self.clouds = None;
            return Ok(());
        };
        if self.gpu.is_none() {
            let capture = CaptureGpu::new(&gpu, shaders.library())?;
            self.gpu = Some(Arc::new(capture));
        }
        let capture = Arc::clone(self.gpu.as_ref().expect("capture made"));
        if self.clouds.is_some() != clouds.is_some() {
            self.bound = None;
        }
        self.bind(&gpu, &capture, &textures, &source, clouds.is_some())?;
        self.clouds = clouds
            .as_ref()
            .map(|field| {
                capture
                    .clouds
                    .prepare(&gpu, field, &capture.clear_sh.coefficients)
            })
            .transpose()?;
        let key = CaptureKey {
            sky: source.key(),
            clouds: clouds
                .as_ref()
                .map(|field| (field.key, Arc::clone(&field.noise))),
        };
        if self.written.as_ref() != Some(&key) {
            match source {
                Source::Black => {}
                Source::Atmosphere { view, .. } => capture.write_view(&gpu, &view)?,
                Source::Cubemap {
                    handle,
                    rotation,
                    luminance,
                } => {
                    let (rotation_sin, rotation_cos) =
                        rotation.rem_euclid(360.0).to_radians().sin_cos();
                    let texture = textures.texture(handle)?;
                    let lod = (texture.width() as f32 / CAPTURE_SIZE as f32)
                        .log2()
                        .clamp(0.0, (texture.mip_level_count() - 1) as f32);
                    capture.write_cubemap(
                        &gpu,
                        &GpuCubemapCapture {
                            rotation_sin,
                            rotation_cos,
                            luminance,
                            lod,
                        },
                    )?;
                }
            }
            self.written = Some(key);
        }
        let count = self.count.load(Ordering::Acquire);
        if count > 0 && self.inserted != Some(count) {
            if self.inserted.is_none() {
                lighting.insert = Some(capture.prefiltered.clone());
            }
            lighting.environment = Some(EnvironmentLighting {
                cube: capture.prefiltered.clone(),
                sh: capture.sh.coefficients.clone(),
                version: count,
            });
            self.inserted = Some(count);
        }
        Ok(())
    }

    /// Make the group the capture reads `source` with, unless the group is
    /// made for it.
    fn bind(
        &mut self,
        gpu: &GpuDevice,
        capture: &CaptureGpu,
        textures: &TextureStore,
        source: &Source,
        clouds: bool,
    ) -> Result<(), ShaderError> {
        let bound = self.bound.as_ref().map(|(bound, _)| bound);
        let group = match (source, bound) {
            (Source::Black, Some(Bound::Black)) => return Ok(()),
            (Source::Black, _) => (Bound::Black, capture.black_group(gpu, clouds)?),
            (Source::Atmosphere { tables, .. }, Some(Bound::Atmosphere(bound)))
                if Arc::ptr_eq(tables, bound) =>
            {
                return Ok(());
            }
            (Source::Cubemap { handle, .. }, Some(Bound::Cubemap(bound))) if handle == bound => {
                return Ok(());
            }
            (Source::Atmosphere { tables, .. }, _) => (
                Bound::Atmosphere(Arc::clone(tables)),
                capture.atmosphere_group(gpu, tables, textures, clouds)?,
            ),
            (Source::Cubemap { handle, .. }, _) => {
                let cube = textures
                    .texture(*handle)?
                    .create_view(&TextureViewDescriptor {
                        label: Some("environment capture source"),
                        dimension: Some(TextureViewDimension::Cube),
                        array_layer_count: Some(6),
                        ..Default::default()
                    });
                (
                    Bound::Cubemap(*handle),
                    capture.cubemap_group(gpu, &cube, clouds)?,
                )
            }
        };
        self.bound = Some(group);
        Ok(())
    }

    /// The capture the scene's sky waits for, if it has one: when the cube
    /// does not hold it yet, or in every frame for `EveryFrame`.
    fn pending(&self, update: SkyEnvironmentUpdate) -> Option<CaptureRun> {
        if !self.active {
            return None;
        }
        let gpu = self.gpu.as_ref()?;
        let (bound, group) = self.bound.as_ref()?;
        let key = self.written.as_ref()?;
        let changed = self
            .captured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            != Some(key);
        (update == SkyEnvironmentUpdate::EveryFrame || changed).then(|| CaptureRun {
            gpu: Arc::clone(gpu),
            kind: match bound {
                Bound::Atmosphere(_) => CaptureKind::Atmosphere,
                Bound::Cubemap(_) => CaptureKind::Cubemap,
                Bound::Black => CaptureKind::Black,
            },
            group: group.clone(),
            clouds: self.clouds.clone(),
            key: key.clone(),
            captured: Arc::clone(&self.captured),
            count: Arc::clone(&self.count),
        })
    }

    /// The cube the capture stores the sky into, before its filtering.
    #[cfg(test)]
    pub(crate) fn cube(&self) -> Option<acacia_gpu::api::Texture> {
        self.gpu.as_ref().map(|gpu| gpu.cube.clone())
    }

    /// How many captures the frame graph ran on this device.
    #[cfg(test)]
    pub(crate) fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }
}

impl Source {
    fn key(&self) -> SkyKey {
        match *self {
            Self::Black => SkyKey::Black,
            Self::Atmosphere {
                view, generation, ..
            } => SkyKey::Atmosphere { generation, view },
            Self::Cubemap {
                handle,
                rotation,
                luminance,
            } => SkyKey::Cubemap {
                handle,
                rotation,
                luminance,
            },
        }
    }
}

impl CaptureRun {
    /// The pass that captures the sky and filters it, after the tables when
    /// the graph builds them.
    fn add_pass(self, graph: &mut RenderGraph) {
        graph.add_compute_pass("environment_capture", |b| {
            for table in [TRANSMITTANCE_LUT, MULTISCATTERING_LUT] {
                if b.has_resource(table) {
                    b.read(table);
                }
            }
            b.set_side_effect();
            b.set_compute_execute(move |context, _| {
                self.gpu
                    .dispatch(context.pass(), self.kind, &self.group, self.clouds.as_ref());
                *self.captured.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(self.key.clone());
                self.count.fetch_add(1, Ordering::Release);
            });
        });
    }
}

/// Add the capture the scene's sky waits for to the frame graph of a
/// pipeline that draws a sky, which captures again by `update`.
pub(crate) fn add_capture(graph: &mut RenderGraph, world: &World, update: SkyEnvironmentUpdate) {
    if let Some(run) = world
        .get_resource::<EnvironmentCapture>()
        .and_then(|capture| capture.pending(update))
    {
        run.add_pass(graph);
    }
}

/// The sky the scene is lit by, which is the sky drawn behind it: the
/// scene's atmosphere, with its tables on this device, unless the scene
/// authors a cubemap sky; otherwise the enabled skybox, once its cubemap is
/// loaded.
fn source(world: &World, textures: &TextureStore) -> Option<Source> {
    let authored = world
        .get_resource::<AuthoredSkyCubemap>()
        .is_some_and(|authored| authored.0.is_some());
    if !authored {
        if let Some((tables, view, generation)) = world
            .get_resource::<AtmosphereLuts>()
            .and_then(|luts| luts.capture(world))
        {
            return Some(Source::Atmosphere {
                tables,
                view,
                generation,
            });
        }
    }
    let skybox = world.get_resource::<Skybox>()?;
    if !skybox.enabled
        || skybox.cubemap == TextureHandle::PLACEHOLDER
        || textures.texture(skybox.cubemap).is_err()
    {
        return None;
    }
    Some(Source::Cubemap {
        handle: skybox.cubemap,
        rotation: skybox.rotation,
        luminance: skybox.intensity,
    })
}

/// Point the capture at the scene's sky before the frame renders, and hand
/// the world's lighting the capture's targets once a capture ran, with the
/// count of captures run, or take them back when the scene has no sky.
pub(crate) fn prepare_environment_capture(world: &mut World) {
    let Some(mut capture) = world.remove_resource::<EnvironmentCapture>() else {
        return;
    };
    let clouds = crate::cloud_render::capture_field(world);
    let mut lighting = Lighting::default();
    if let Err(error) = capture.prepare(world, &mut lighting, clouds) {
        tracing::warn!("Environment capture failed: {error}");
    }
    world.insert_resource(capture);
    if lighting.remove {
        world.remove_resource::<IblPrefilteredEnv>();
        world.remove_resource::<EnvironmentLighting>();
    }
    if let Some(prefiltered) = lighting.insert {
        world.insert_resource(prefiltered);
    }
    if let Some(environment) = lighting.environment {
        world.insert_resource(environment);
    }
}

pub(crate) fn cloud_sky(world: &World) -> Option<acacia_gpu::api::Buffer> {
    let capture = world.get_resource::<EnvironmentCapture>()?;
    if !capture.active || capture.count.load(Ordering::Acquire) == 0 {
        return None;
    }
    let gpu = capture.gpu.as_ref()?;
    Some(
        if capture.clouds.is_some() {
            &gpu.clear_sh
        } else {
            &gpu.sh
        }
        .coefficients
        .clone(),
    )
}

/// The clear sky whose coefficients the cloud view currently samples.
pub(crate) fn cloud_sky_key(world: &World) -> Option<SkyKey> {
    let capture = world.get_resource::<EnvironmentCapture>()?;
    if !capture.active || capture.count.load(Ordering::Acquire) == 0 {
        return None;
    }
    let key = capture
        .captured
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|key| key.sky);
    key
}
