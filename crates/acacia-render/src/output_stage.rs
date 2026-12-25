//! The output stage: the last pass of every frame a player sees. While the
//! color vision filter draws something or the brightness of [`Graphics`] is
//! not `1`, the outputs of a frame into a window, the editor's game view or a
//! test target draw into a texture of the target's size and format in place
//! of the target, and one pass of the shared color-matrix filter draws that
//! texture into the target. Every camera, overlay, script pipeline and pass
//! that writes the frame so passes through the stage once, whatever drew it;
//! a render texture, editor viewport, picking target or thumbnail never does.
//!
//! The stage's input is the whole frame at the target's size: the texture
//! every output of the frame imports as
//! [`FRAME_TARGET_GRAPH_OUTPUT`](crate::FRAME_TARGET_GRAPH_OUTPUT), as the
//! last pass that writes it left it, such as `acacia-render2d`'s
//! `sprites_upscale` of a 2D camera's virtual resolution. The stage runs after
//! `EndFrameRendering`, so it follows that pass, whatever size an output drew
//! its scene at before it, and the bars an output clears around its viewport
//! are part of its input.
//!
//! While it draws nothing the stage does nothing: a frame's outputs draw
//! into its target as they would without it, and the stage holds no
//! texture past the end of the first frame that drew none through it.

use acacia_ecs::{Resource, World};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
use acacia_shader::ShaderVariantCache;

use crate::color_vision::{IDENTITY, Matrix};
use crate::driver::{RenderGraphExecuteError, execute_graph};
use crate::filters::{
    ColorMatrixOutput, FilterGpu, FilterGpuCell, FilterGpuError, FilterKind, FilterUniformSlot,
    record_color_matrix_output,
};
use crate::frame_target::{FrameTarget, FrameTargetKind};
use crate::graph::RhiRenderGraph;
use crate::{AcaciaRenderPipelineAsset, ColorVision, Graphics};

/// The graph name of the texture a frame's outputs drew into.
const STAGED_FRAME: &str = "output_stage_frame";

/// The name of the stage's pass.
pub(crate) const OUTPUT_STAGE_PASS: &str = "output_stage";

#[derive(Debug, thiserror::Error)]
enum OutputStageError {
    #[error("the output stage requires a GpuDevice and a ShaderVariantCache")]
    MissingResource,
    #[error("the output stage cannot draw the frame: {0}")]
    Filter(#[from] FilterGpuError),
    #[error("the output stage lost the texture the frame was drawn into")]
    MissingFrame,
    #[error("{0}")]
    Graph(#[from] RenderGraphExecuteError),
}

/// A texture the frames of one size and format draw into before the stage.
struct StageTexture {
    texture: GpuTextureId,
    width: u32,
    height: u32,
    format: TextureFormat,
    params: FilterUniformSlot,
    /// Whether a frame drew through it since the last frame end.
    used: bool,
}

/// The textures the output stage draws frames through, kept from one frame
/// to the next: one for each size and format a frame drew through since the
/// last frame end, which windows of one size share.
#[derive(Default)]
pub(crate) struct OutputStage {
    textures: Vec<StageTexture>,
    filters: FilterGpuCell,
}

impl Resource for OutputStage {}

impl OutputStage {
    /// The texture a frame of this size and format draws into, made the
    /// first time a frame of it draws through the stage, or `None` without a
    /// device or a texture store.
    fn texture_for(
        &mut self,
        world: &mut World,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Option<&StageTexture> {
        let found = self
            .textures
            .iter()
            .position(|entry| (entry.width, entry.height, entry.format) == (width, height, format));
        let index = match found {
            Some(index) => index,
            None => {
                let gpu = world.get_resource::<GpuDevice>()?.clone();
                let mut textures = world.get_resource_mut::<TextureStore>()?;
                let texture = textures.create(
                    &gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        format,
                        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    )
                    .with_label(STAGED_FRAME),
                );
                self.textures.push(StageTexture {
                    texture,
                    width,
                    height,
                    format,
                    params: FilterUniformSlot::new("output_stage_params"),
                    used: false,
                });
                self.textures.len() - 1
            }
        };
        let entry = &mut self.textures[index];
        entry.used = true;
        Some(entry)
    }

    /// Keep the textures a frame drew through since the last frame end, and
    /// hand back the others to release.
    fn end_frame(&mut self) -> Vec<GpuTextureId> {
        let mut unused = Vec::new();
        self.textures.retain_mut(|entry| {
            let used = std::mem::take(&mut entry.used);
            if !used {
                unused.push(entry.texture);
            }
            used
        });
        unused
    }
}

/// What the stage draws a frame through: the color vision matrix, the
/// identity while the filter is off, and the power `1 / brightness` each
/// color is raised to.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StageFilter {
    matrix: Matrix,
    exponent: f32,
}

/// A frame the output stage draws: its target, redirected to the stage's
/// texture, and what the stage draws that texture through.
pub(crate) struct StagedFrame {
    target: FrameTarget,
    output: ColorMatrixOutput,
    params: FilterUniformSlot,
}

impl StagedFrame {
    /// The target the frame's outputs draw into.
    pub(crate) fn target(&self) -> &FrameTarget {
        &self.target
    }
}

/// What a frame into `target` is drawn through, or `None` when it goes
/// straight to its target: only a window, the editor's game view or a test
/// target shows a player the frame, and such targets are single-sampled.
fn stage_filter(world: &World, target: &FrameTarget) -> Option<StageFilter> {
    let shown = matches!(
        target.kind,
        FrameTargetKind::Swapchain | FrameTargetKind::GameView | FrameTargetKind::Test
    );
    if !shown || target.sample_count != 1 {
        return None;
    }
    let authored = world
        .get_resource::<AcaciaRenderPipelineAsset>()
        .map(|settings| settings.color_vision)
        .unwrap_or_default();
    let filter = world
        .get_resource::<ColorVision>()
        .map_or(authored, |vision| vision.over(authored));
    let brightness = world
        .get_resource::<Graphics>()
        .map_or(1.0, |graphics| graphics.brightness());
    let matrix = filter.matrix();
    if matrix.is_none() && brightness == 1.0 {
        return None;
    }
    Some(StageFilter {
        matrix: matrix.unwrap_or(IDENTITY),
        exponent: brightness_exponent(brightness),
    })
}

/// The power that shows a frame at `brightness`: its inverse, kept a finite
/// normal float, since the inverse of a brightness near the ends of the
/// floats is not one.
fn brightness_exponent(brightness: f32) -> f32 {
    brightness.recip().clamp(f32::MIN_POSITIVE, f32::MAX)
}

/// What the stage draws a frame of `format` through `filter` with. A format
/// without an sRGB view holds the color a display shows encoded, as every
/// pass that draws into a frame writes it.
fn output(filter: &StageFilter, format: TextureFormat) -> ColorMatrixOutput {
    let row = |row: &[f32; 3]| [row[0], row[1], row[2], 0.0];
    ColorMatrixOutput {
        rows: [row(&filter.matrix[0]), row(&filter.matrix[1]), row(&filter.matrix[2])],
        exponent: filter.exponent,
        encoded: !format.is_srgb(),
    }
}

/// Begin a frame into `target`. When the stage draws it, the frame's outputs
/// draw into the returned frame's target, which [`finish`] then draws into
/// `target`; else they draw into `target` itself.
pub(crate) fn begin(world: &mut World, target: &FrameTarget) -> Option<StagedFrame> {
    let filter = stage_filter(world, target)?;
    let mut stage = world.remove_resource::<OutputStage>().unwrap_or_default();
    let staged = stage
        .texture_for(world, target.width, target.height, target.format)
        .map(|entry| StagedFrame {
            target: target.redirected(entry.texture),
            output: output(&filter, target.format),
            params: entry.params.clone(),
        });
    world.insert_resource(stage);
    staged
}

/// Draw the frame `staged` holds into `target`, once every output of the
/// frame has drawn. A failure is the frame's.
pub(crate) fn finish(world: &mut World, staged: StagedFrame, target: &FrameTarget) {
    if let Err(error) = draw(world, staged, target) {
        tracing::error!("output stage failed: {error}");
        target.record_render_failure(Box::new(error));
    }
}

fn draw(world: &mut World, staged: StagedFrame, target: &FrameTarget) -> Result<(), OutputStageError> {
    let filters = {
        let (Some(gpu), Some(shaders), Some(stage)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
            world.get_resource::<OutputStage>(),
        ) else {
            return Err(OutputStageError::MissingResource);
        };
        let filters = FilterGpu::resolve(Some(world), &stage.filters, &gpu, &shaders)?;
        filters.pipeline(&gpu, FilterKind::ColorMatrix, target.format, target.sample_count)?;
        filters
    };
    let output_name = target.output_resource();
    let mut graph = RhiRenderGraph::new(target.width, target.height);
    graph.import_texture(STAGED_FRAME, staged.target.texture);
    graph.import_texture(output_name, target.texture);
    graph.set_output(output_name);
    let (format, samples) = (target.format, target.sample_count);
    let frame = target.clone();
    graph.add_pass(OUTPUT_STAGE_PASS, move |builder| {
        let source = builder.read(STAGED_FRAME);
        builder.write_to(output_name);
        builder.set_execute(move |ctx, res| {
            let view = res
                .allocations
                .texture_handle(source)
                .and_then(|handle| res.textures.view(handle).ok());
            let Some(view) = view else {
                frame.record_render_failure(Box::new(OutputStageError::MissingFrame));
                return;
            };
            let recorded = record_color_matrix_output(
                ctx,
                res.gpu,
                &filters,
                &staged.params,
                format,
                samples,
                view,
                &staged.output,
            );
            if let Err(error) = recorded {
                frame.record_render_failure(Box::new(OutputStageError::Filter(error)));
            }
        });
    });
    execute_graph(&mut graph, world)?;
    Ok(())
}

/// Frame end: release the textures no frame drew through since the last
/// frame end, and the stage itself once it holds none.
pub(crate) fn end_output_stage_frame(world: &mut World) {
    let Some(mut stage) = world.remove_resource::<OutputStage>() else {
        return;
    };
    let unused = stage.end_frame();
    if !unused.is_empty()
        && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
    {
        for texture in unused {
            let _ = textures.release(texture);
        }
    }
    if !stage.textures.is_empty() {
        world.insert_resource(stage);
    }
}

#[cfg(test)]
#[path = "tests/output_stage/mod.rs"]
mod tests;
