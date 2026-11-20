use super::*;
use crate::resource::VirtualResourceDesc;

impl DepthResolveGpu {
    pub(crate) fn warm(
        &self,
        gpu: &GpuDevice,
        graph: &RenderGraph,
        order: &[PassId],
    ) -> Result<(), GpuError> {
        let format = |id: VirtualResourceId| match graph.resources[id.0 as usize].desc {
            VirtualResourceDesc::Texture { format, .. } => Ok(format),
            _ => Err(GpuError::Command(
                "resolve source is not a graph texture".into(),
            )),
        };
        for resolve in plan_depth_resolves(graph, order) {
            if let Some(companion) = resolve.companion {
                if let Some(packed) = graph.resources[companion.0 as usize].packed_color {
                    self.packed
                        .as_ref()
                        .ok_or_else(|| {
                            GpuError::Command("packed carrier resolver unavailable".into())
                        })?
                        .pipeline(
                            gpu,
                            format(companion)?,
                            packed.kind,
                            resolve.alpha_model.is_some(),
                        )?;
                } else {
                    self.pipeline(gpu, format(companion)?, None)?;
                }
            } else {
                self.pipeline(
                    gpu,
                    format(resolve.depth)?,
                    resolve.motion.map(format).transpose()?,
                )?;
            }
        }
        Ok(())
    }
}
