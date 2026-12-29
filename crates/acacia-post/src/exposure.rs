//! Measuring the luminance each 3D camera view sees, for automatic exposure.
//!
//! [`AcaciaExposureMeterFeature`] adds a compute pass to a view's graph that counts
//! the log2 luminance of the view's resolved, pre-exposed scene colour in a
//! [`LuminanceHistogram`], on a grid of at most 256 by 144 points laid evenly
//! over the view. The histogram goes back to the CPU through the view's
//! [`LuminanceMeter`], a ring of three readback buffers held in the view's
//! [`ViewState`](acacia_render::ViewState), and
//! [`read_back_view_luminance`] reads it at a frame end once the GPU has
//! finished with it, one to three frames after it was measured, without
//! waiting for the GPU. Only the views of Automatic cameras measure, and
//! [`adapt_camera_exposure`] adapts each such camera to the newest
//! measurement of its views.

mod gpu;
mod meter;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, BufferInitDescriptor, CommandEncoderDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::RenderPassEvent;
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderCameraOutput, ExposureMode};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{CurrentViewHistory, ViewHistoryStore, ViewKey};
use acacia_render3d::{Camera3D, ExposureMetering, adapt_automatic_exposure, camera_3d_exposure_mode};
use acacia_rhi::{BufferUsages, SubmissionId};
use glam::{UVec2, Vec2};

use crate::uniforms::ExposureHistogramParamsGpu;

pub use gpu::{ExposureMeterPipeline, install_exposure_meter};
pub use meter::{LUMINANCE_READBACK_FRAMES, LuminanceMeter};

/// How many bins a [`LuminanceHistogram`] has.
pub const LUMINANCE_HISTOGRAM_BINS: usize = 256;

/// log2 of the darkest pre-exposed luminance the histogram's bin 1 counts.
pub const LUMINANCE_HISTOGRAM_MIN_LOG2: f32 = -16.0;

/// log2 of the pre-exposed luminance the histogram's last bin starts to
/// count everything brighter than.
pub const LUMINANCE_HISTOGRAM_MAX_LOG2: f32 = 16.0;

/// The most points across and down the grid a view's luminance is measured
/// on.
pub const LUMINANCE_GRID_MAX: (u32, u32) = (256, 144);

const HISTOGRAM_BYTES: u64 = LUMINANCE_HISTOGRAM_BINS as u64 * 4;
const WORKGROUP_SIZE: u32 = 16;

/// The luminance a camera view saw in one frame: how much of the points
/// measured over the view, each counting its metering weight, fell in each
/// bin of log2 luminance.
#[derive(Debug, Clone, PartialEq)]
pub struct LuminanceHistogram {
    /// Bin 0 weighs black points, points darker than
    /// [`LUMINANCE_HISTOGRAM_MIN_LOG2`] and those that are not a number. Bins
    /// 1 to 255 split the pre-exposed log2 luminance up to
    /// [`LUMINANCE_HISTOGRAM_MAX_LOG2`] evenly, the last also counting
    /// brighter points.
    pub bins: [u32; LUMINANCE_HISTOGRAM_BINS],
    /// The exposure the measured light was multiplied by before it reached
    /// `hdr`, which [`Self::bin_log2_luminance`] takes back out.
    pub pre_exposure: f32,
}

impl LuminanceHistogram {
    /// The weight of every point the histogram counts.
    pub fn count(&self) -> u64 {
        self.bins.iter().map(|&count| u64::from(count)).sum()
    }

    /// The average log2 scene luminance of the points, by weight, between
    /// the `low_fraction` and the `high_fraction` of the whole weight in
    /// order of luminance, which leaves the darkest and the brightest
    /// points out. Bin 0 counts at the darkest luminance the histogram
    /// measures. `None` for a histogram that counts nothing.
    pub fn average_log2_luminance(&self, low_fraction: f32, high_fraction: f32) -> Option<f32> {
        let total = self.count();
        if total == 0 {
            return None;
        }
        let share = |fraction: f32| total as f64 * f64::from(fraction.clamp(0.0, 1.0));
        let low = (share(low_fraction) as u64).min(total - 1);
        let high = (share(high_fraction).ceil() as u64).clamp(low + 1, total);
        let mut below = 0;
        let mut sum = 0.0;
        for (bin, &count) in self.bins.iter().enumerate() {
            let (start, end) = (below, below + u64::from(count));
            below = end;
            let taken = end.min(high).saturating_sub(start.max(low));
            if taken > 0 {
                let log2_luminance = self
                    .bin_log2_luminance(bin)
                    .unwrap_or(LUMINANCE_HISTOGRAM_MIN_LOG2 - self.pre_exposure.log2());
                sum += taken as f64 * f64::from(log2_luminance);
            }
        }
        let average = (sum / (high - low) as f64) as f32;
        average.is_finite().then_some(average)
    }

    /// log2 of the scene luminance, in cd/m², at the middle of `bin`. `None`
    /// for bin 0, which has no luminance of its own, and past the last bin.
    pub fn bin_log2_luminance(&self, bin: usize) -> Option<f32> {
        if bin == 0 || bin >= LUMINANCE_HISTOGRAM_BINS {
            return None;
        }
        let pre_exposed = LUMINANCE_HISTOGRAM_MIN_LOG2 + (bin as f32 - 0.5) * BIN_STOPS;
        Some(pre_exposed - self.pre_exposure.log2())
    }

    fn from_bytes(bytes: &[u8], pre_exposure: f32) -> Option<Self> {
        let (words, []) = bytes.as_chunks::<4>() else {
            return None;
        };
        let bins = <[[u8; 4]; LUMINANCE_HISTOGRAM_BINS]>::try_from(words).ok()?;
        Some(Self {
            bins: bins.map(u32::from_le_bytes),
            pre_exposure,
        })
    }
}

/// How many stops each of bins 1 to 255 spans.
const BIN_STOPS: f32 = (LUMINANCE_HISTOGRAM_MAX_LOG2 - LUMINANCE_HISTOGRAM_MIN_LOG2) / 255.0;

/// The bin a point of pre-exposed luminance `luminance` falls in, as the
/// measuring pass bins it.
pub fn luminance_bin(luminance: f32) -> usize {
    let log2_luminance = luminance.log2();
    if luminance.is_nan() || luminance <= 0.0 || log2_luminance < LUMINANCE_HISTOGRAM_MIN_LOG2 {
        return 0;
    }
    let position = ((log2_luminance - LUMINANCE_HISTOGRAM_MIN_LOG2)
        / (LUMINANCE_HISTOGRAM_MAX_LOG2 - LUMINANCE_HISTOGRAM_MIN_LOG2))
        .min(1.0);
    1 + ((position * 255.0) as usize).min(254)
}

/// The grid the luminance of a view `width` by `height` pixels is measured
/// on: a point per pixel of a view that fits in [`LUMINANCE_GRID_MAX`], else
/// as many points as fit with the view's proportions.
pub fn luminance_grid(width: u32, height: u32) -> (u32, u32) {
    let (most_across, most_down) = LUMINANCE_GRID_MAX;
    let (width, height) = (width.max(1), height.max(1));
    let scale = (most_across as f32 / width as f32)
        .min(most_down as f32 / height as f32)
        .min(1.0);
    let points = |pixels: u32, most: u32| ((pixels as f32 * scale).round() as u32).clamp(1, most);
    (points(width, most_across), points(height, most_down))
}

/// How much the point at `cell`, from 0 to 1 across and down a view `size`
/// pixels, counts under `metering`, as the measuring pass weighs it: its
/// distance from the centre is measured in pixels, as a share of half the
/// view's shorter side. Centre-weighted metering counts the centre sixteen
/// times as much as the edges; spot metering counts only the fifth of that
/// distance around the centre.
pub fn metering_weight(metering: ExposureMetering, cell: Vec2, size: Vec2) -> u32 {
    if metering == ExposureMetering::Average {
        return 1;
    }
    let radius = ((cell - 0.5) * size).length() / (0.5 * size.min_element());
    if metering == ExposureMetering::CenterWeighted {
        let falloff = (1.0 - radius).max(0.0);
        return 1 + (15.0 * falloff * falloff) as u32;
    }
    u32::from(radius <= 0.2)
}

/// The latest luminance measured for the view `view` that reached the CPU.
pub fn view_luminance(world: &World, view: &ViewKey) -> Option<LuminanceHistogram> {
    world
        .get_resource::<ViewHistoryStore>()?
        .state(view)?
        .get::<LuminanceMeter>()?
        .latest()
}

/// Measures the luminance of each view of an Automatic camera it draws in,
/// from the view's latest scene colour, for automatic exposure to adapt
/// to. It reads the colour after any multisampled draw into it is resolved.
pub struct AcaciaExposureMeterFeature;

/// How the camera being rendered meters its view, when it is a 3D camera
/// that exposes automatically.
fn automatic_metering(world: &World) -> Option<ExposureMetering> {
    let entity = world.get_resource::<CurrentRenderCamera>()?.entity?;
    let camera = world.get_component::<Camera3D>(entity)?;
    (camera_3d_exposure_mode(world, &camera) == ExposureMode::Automatic).then_some(camera.exposure().metering)
}

fn exposure_needs_frames(world: &World, history: &CurrentViewHistory, meter: &LuminanceMeter) -> bool {
    let Some(entity) = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity)
    else {
        return false;
    };
    let Some(camera) = world.get_component::<Camera3D>(entity) else {
        return false;
    };
    let exposure = if let Some(zones) = acacia_render::CurrentRenderZones::current(world) {
        acacia_render3d::camera_3d_exposure_for_query(world, entity, &camera, Some(&zones.query))
    } else {
        acacia_render3d::camera_3d_exposure(world, entity, &camera)
    };
    let convergence = history.state().get_or_default::<acacia_render::RenderConvergence>();
    if convergence.stable_frames() <= 1 {
        meter.expect_new_measurement();
    }
    let Some(histogram) = meter.latest_current() else {
        return true;
    };
    let (low, high) = exposure.settings.metered_fractions();
    let Some(luminance) = histogram.average_log2_luminance(low, high) else {
        return true;
    };
    exposure_is_adapting(exposure, luminance)
}

fn exposure_is_adapting(exposure: acacia_render3d::CameraExposure, luminance: f32) -> bool {
    let target = exposure.settings.automatic_target_ev100(luminance);
    let speed = if target > exposure.ev100 {
        exposure.settings.dark_to_light_speed
    } else {
        exposure.settings.light_to_dark_speed
    };
    // Half a histogram bin is the precision of the measured target. A
    // disabled adaptation cannot improve with additional rendering.
    speed.is_finite() && speed > 0.0 && (target - exposure.ev100).abs() > BIN_STOPS * 0.5
}

impl AcaciaRenderFeature for AcaciaExposureMeterFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::exposure"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        300
    }

    fn name(&self) -> &str {
        "Exposure meter"
    }

    fn description(&self) -> &str {
        "Measures the luminance each camera view sees, for automatic exposure"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !graph.has_resource(graph.scene_color()) {
                return;
            }
            let Some(metering) = automatic_metering(world) else {
                return;
            };
            let Some(history) = world.get_resource::<CurrentViewHistory>() else {
                return;
            };
            let meter = history.state().get_or_default::<LuminanceMeter>();
            let convergence = history.state().get_or_default::<acacia_render::RenderConvergence>();
            convergence.request_frames(u32::from(exposure_needs_frames(world, &history, &meter)));
            let Some(pipeline) = world
                .get_resource::<ExposureMeterPipeline>()
                .map(|pipeline| pipeline.clone())
            else {
                return;
            };
            let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| GpuDevice::clone(&gpu)) else {
                return;
            };
            let pre_exposure = world
                .get_resource::<CurrentRenderCameraOutput>()
                .map_or(1.0, |output| output.pre_exposure);
            let (slot, histogram) = match meter.reserve(&gpu, pre_exposure) {
                Ok(Some(slot)) => slot,
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!("exposure: luminance readback buffers failed: {error}");
                    return;
                }
            };
            let grid = luminance_grid(graph.viewport_width(), graph.viewport_height());
            let params = ExposureHistogramParamsGpu {
                grid: UVec2::new(grid.0, grid.1),
                min_log2: LUMINANCE_HISTOGRAM_MIN_LOG2,
                log2_range: LUMINANCE_HISTOGRAM_MAX_LOG2 - LUMINANCE_HISTOGRAM_MIN_LOG2,
                metering: acacia_render3d::engine::exposure_metering_index(metering),
            };

            graph.add_compute_pass("exposure_histogram", |builder| {
                let input = builder.read_scene_color();
                // The histogram leaves the graph for the CPU.
                builder.keep();
                builder.set_compute_execute(move |context, resources| {
                    let Some(hdr) = resources
                        .allocations
                        .texture_handle(input)
                        .and_then(|handle| resources.textures.view(handle).ok())
                    else {
                        tracing::warn!("exposure: scene colour texture missing");
                        return;
                    };
                    let Ok(params_buffer) = resources.gpu.create_buffer_init(&BufferInitDescriptor {
                        label: Some("exposure_histogram_params"),
                        contents: &params.encode(),
                        usage: BufferUsages::UNIFORM,
                    }) else {
                        tracing::warn!("exposure: parameter buffer creation failed");
                        return;
                    };
                    let Ok(bind_group) = resources.gpu.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("exposure_histogram"),
                        layout: &pipeline.0.layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: params_buffer.as_entire_binding(),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::TextureView(hdr),
                            },
                            BindGroupEntry {
                                binding: 2,
                                resource: histogram.as_entire_binding(),
                            },
                        ],
                    }) else {
                        tracing::warn!("exposure: bind group creation failed");
                        return;
                    };
                    context.write_buffer(&histogram, 0, &[0; HISTOGRAM_BYTES as usize]);
                    let pass = context.pass();
                    pass.set_pipeline(&pipeline.0.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(grid.0.div_ceil(WORKGROUP_SIZE), grid.1.div_ceil(WORKGROUP_SIZE), 1);
                    meter.measured(slot);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaExposureMeterFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}

/// Frame-end system: copy the luminance each view measured this frame for
/// the CPU, and read each measurement the GPU has finished with, without
/// waiting for the others.
pub fn read_back_view_luminance(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| GpuDevice::clone(&gpu)) else {
        return;
    };
    let meters: Vec<Arc<LuminanceMeter>> = match world.get_resource::<ViewHistoryStore>() {
        Some(store) => store
            .states()
            .filter_map(|(_, state)| state.get::<LuminanceMeter>())
            .collect(),
        None => return,
    };
    if meters.is_empty() {
        return;
    }
    if let Err(error) = read_back(&gpu, &meters) {
        tracing::warn!("exposure: luminance readback failed: {error}");
    }
}

/// Frame-end system, after [`read_back_view_luminance`]: adapt each
/// Automatic camera to the newest luminance any of its views measured,
/// through [`adapt_automatic_exposure`].
pub fn adapt_camera_exposure(world: &mut World) {
    let measured = camera_luminance(world);
    adapt_automatic_exposure(world, |camera, settings| {
        let (low, high) = settings.metered_fractions();
        measured.get(&camera)?.average_log2_luminance(low, high)
    });
}

/// The newest luminance that reached the CPU for each camera, of all its
/// views.
fn camera_luminance(world: &World) -> HashMap<Entity, LuminanceHistogram> {
    let mut newest: HashMap<Entity, (SubmissionId, LuminanceHistogram)> = HashMap::new();
    let Some(store) = world.get_resource::<ViewHistoryStore>() else {
        return HashMap::new();
    };
    for (view, state) in store.states() {
        let (Some(camera), Some(meter)) = (view.camera, state.get::<LuminanceMeter>()) else {
            continue;
        };
        let Some((at, histogram)) = meter.latest_measured() else {
            continue;
        };
        if newest.get(&camera).is_none_or(|(newer, _)| at > *newer) {
            newest.insert(camera, (at, histogram));
        }
    }
    newest
        .into_iter()
        .map(|(camera, (_, histogram))| (camera, histogram))
        .collect()
}

fn read_back(gpu: &GpuDevice, meters: &[Arc<LuminanceMeter>]) -> Result<(), GpuError> {
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("luminance_readback"),
    });
    let mut recorded = false;
    for meter in meters {
        recorded |= meter.record_copies(&mut encoder);
    }
    if recorded {
        let submission = gpu.submit(encoder.finish());
        let submitted = submission.as_ref().ok().copied();
        for meter in meters {
            meter.submitted(submitted);
        }
        submission?;
    }
    let completed = gpu.poll()?.latest_completed;
    for meter in meters {
        meter.read_completed(gpu, completed)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/exposure/mod.rs"]
mod tests;
