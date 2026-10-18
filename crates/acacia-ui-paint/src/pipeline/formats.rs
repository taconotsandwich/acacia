use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderError, ShaderLibrary};

use super::UiPipelineRes;

/// The UI pipelines for every color format the frame draws UI into. Each set
/// shares the first one's layouts and samplers, so the bind groups the upload
/// builds against it serve them all. ECS Resource.
pub struct UiPipelines {
    sets: Vec<UiPipelineRes>,
}

impl Resource for UiPipelines {}

impl UiPipelines {
    /// Pipelines drawing into each of `target_formats`, which must not be
    /// empty.
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_formats: &[acacia_gpu::api::TextureFormat],
        depth_format: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let (&first, rest) = target_formats
            .split_first()
            .expect("UI pipelines need a target format");
        let first = UiPipelineRes::new(gpu, shaders, first, depth_format)?;
        let mut sets = Vec::with_capacity(target_formats.len());
        for &format in rest {
            sets.push(first.with_target_format(gpu, shaders, format)?);
        }
        sets.insert(0, first);
        Ok(Self { sets })
    }

    /// The set whose layouts the frame's bind groups are built against.
    pub fn bindings(&self) -> &UiPipelineRes {
        &self.sets[0]
    }

    pub fn for_format(&self, format: acacia_gpu::api::TextureFormat) -> Option<&UiPipelineRes> {
        self.sets.iter().find(|set| set.target_format == format)
    }

    /// Whether the sets draw into exactly `target_formats`, in any order, over
    /// `depth_format`.
    pub fn draw_into(
        &self,
        target_formats: &[acacia_gpu::api::TextureFormat],
        depth_format: acacia_gpu::api::TextureFormat,
    ) -> bool {
        self.sets.len() == target_formats.len()
            && target_formats
                .iter()
                .all(|&format| self.for_format(format).is_some())
            && self.sets.iter().all(|set| set.depth_format == depth_format)
    }
}
