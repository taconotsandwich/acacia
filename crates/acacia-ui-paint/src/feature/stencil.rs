use super::*;

use crate::clip::{ClipId, ClipTree};

/// A clip intersection in one stencil bit. Start filled, then erase each shape's exterior.
pub(super) struct UiStencilCut {
    enabled: bool,
    current: Option<ClipId>,
    marked: bool,
    view_offset: u32,
    stop: ClipId,
}
impl UiStencilCut {
    pub(super) fn new(enabled: bool, stop: ClipId) -> Self {
        Self {
            enabled,
            current: None,
            marked: false,
            view_offset: 0,
            stop,
        }
    }
    pub(super) fn holds(&self, clip: ClipId) -> bool {
        self.current == Some(clip)
    }
    pub(super) fn enter(
        &mut self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        pipeline: &UiPipelineRes,
        buffers: &UiGpuBuffers,
        clips: &ClipTree,
        clip: ClipId,
        view_offset: u32,
    ) {
        if !self.enabled || self.holds(clip) {
            return;
        }
        self.current = Some(clip);
        self.view_offset = view_offset;
        let chain = clips.stencil_chain_since(clip, self.stop);
        self.marked = !chain.is_empty();
        if chain.is_empty() {
            pass.set_stencil_reference(0);
            return;
        }
        let Some(group) = &buffers.frame().clip_mask_bg else {
            return;
        };
        pass.set_stencil_reference(1);
        pass.set_pipeline(&pipeline.stencil.reset);
        pass.set_bind_group(0, group, &[view_offset, 0]);
        pass.draw(0..6, 0..1);
        pass.set_stencil_reference(0);
        pass.set_pipeline(&pipeline.stencil.mask);
        for slot in chain {
            pass.set_bind_group(0, group, &[view_offset, buffers.clip_mask_offset(slot)]);
            pass.draw(0..6, 0..1);
        }
        pass.set_stencil_reference(1);
    }
    pub(super) fn leave(
        &mut self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        pipeline: &UiPipelineRes,
        buffers: &UiGpuBuffers,
    ) {
        self.current = None;
        if !self.enabled || !self.marked {
            return;
        }
        self.marked = false;
        let Some(group) = &buffers.frame().clip_mask_bg else {
            return;
        };
        pass.set_stencil_reference(0);
        pass.set_pipeline(&pipeline.stencil.reset);
        pass.set_bind_group(0, group, &[self.view_offset, 0]);
        pass.draw(0..6, 0..1);
    }
}

/// The pipeline one batch is drawn through, out of the flavours its kind has.
///
/// The three attachment shapes a UI pass comes in are exclusive: a pass either
/// shares a camera's depth buffer, or carries a stencil of its own to cut
/// shapes with, or has neither.
pub(super) fn batch_pipeline(
    pipeline_res: &UiPipelineRes,
    kind: BatchKind,
    depth_test: bool,
    depth_attachment: bool,
    stencil: bool,
) -> &acacia_gpu::api::RenderPipeline {
    match kind {
        BatchKind::Path => {
            if stencil {
                &pipeline_res.path.stencil
            } else if depth_test {
                &pipeline_res.path.depth
            } else if depth_attachment {
                &pipeline_res.path.depth_always
            } else {
                &pipeline_res.path.plain
            }
        }
        BatchKind::Shadow => {
            if stencil {
                &pipeline_res.stencil.shadow
            } else if depth_test {
                &pipeline_res.shadow_depth_pipeline
            } else if depth_attachment {
                &pipeline_res.shadow_depth_always_pipeline
            } else {
                &pipeline_res.shadow_pipeline
            }
        }
        BatchKind::Rect => {
            if stencil {
                &pipeline_res.stencil.rect
            } else if depth_test {
                &pipeline_res.rect_depth_pipeline
            } else if depth_attachment {
                &pipeline_res.rect_depth_always_pipeline
            } else {
                &pipeline_res.rect_pipeline
            }
        }
        BatchKind::Text => {
            if stencil {
                &pipeline_res.stencil.text
            } else if depth_test {
                &pipeline_res.text_depth_pipeline
            } else if depth_attachment {
                &pipeline_res.text_depth_always_pipeline
            } else {
                &pipeline_res.text_pipeline
            }
        }
        BatchKind::Image => {
            if stencil {
                &pipeline_res.stencil.image
            } else if depth_test {
                &pipeline_res.image_depth_pipeline
            } else if depth_attachment {
                &pipeline_res.image_depth_always_pipeline
            } else {
                &pipeline_res.image_pipeline
            }
        }
        BatchKind::Gradient => {
            if stencil {
                &pipeline_res.stencil.gradient
            } else if depth_test {
                &pipeline_res.gradient_depth_pipeline
            } else if depth_attachment {
                &pipeline_res.gradient_depth_always_pipeline
            } else {
                &pipeline_res.gradient_pipeline
            }
        }
    }
}
