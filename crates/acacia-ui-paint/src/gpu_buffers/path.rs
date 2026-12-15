use super::frame::StorageInstanceSlot;
use crate::{UIPathVertex, UIPipelineRes};
use acacia_gpu::{GpuDevice, GpuError, api};

#[derive(Default)]
pub struct UIPathGpuBuffer {
    slot: StorageInstanceSlot,
    bound_layout: Option<api::BindGroupLayout>,
    bytes: Vec<u8>,
}

impl UIPathGpuBuffer {
    pub(super) fn buffer(&self) -> Option<&api::Buffer> {
        self.slot.buffer.as_ref()
    }

    pub fn bind_group(&self) -> Option<&api::BindGroup> {
        self.slot.bind_group.as_ref()
    }

    pub(super) fn invalidate_bind_group(&mut self) {
        self.slot.bind_group = None;
    }

    pub(super) fn upload(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UIPipelineRes,
        view: &api::Buffer,
        vertices: &[UIPathVertex],
    ) -> Result<(), GpuError> {
        if vertices.is_empty() {
            return Ok(());
        }
        let grow = self.slot.ensure(
            gpu,
            vertices.len(),
            std::mem::size_of::<UIPathVertex>(),
            "ui_path_buffer",
        )?;
        if grow {
            self.bytes.clear();
        }
        if grow || self.slot.bind_group.is_none() || self.bound_layout.as_ref() != Some(&pipeline.view_bg_layout) {
            self.slot
                .rebuild_bind_group(gpu, &pipeline.view_bg_layout, Some(view), "ui_path_bg")?;
            self.bound_layout = Some(pipeline.view_bg_layout.clone());
        }
        if let Some(buffer) = &self.slot.buffer {
            super::upload_if_changed(gpu, buffer, &mut self.bytes, bytemuck::cast_slice(vertices))?;
        }
        Ok(())
    }
}

impl super::UIGpuBuffers {
    pub fn upload_path_vertices(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UIPipelineRes,
        vertices: &[UIPathVertex],
    ) -> Result<(), GpuError> {
        let frame = self.frames.current_mut();
        let Some(view) = &frame.view_buffer else {
            return Ok(());
        };
        frame.path.upload(gpu, pipeline, view, vertices)
    }

    pub fn upload_draw_list_paths(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UIPipelineRes,
        vertices: &[UIPathVertex],
        linear_indices: &std::collections::HashSet<usize>,
    ) -> Result<(), GpuError> {
        if linear_indices.is_empty() {
            return self.upload_path_vertices(gpu, pipeline, vertices);
        }
        let encoded: Vec<UIPathVertex> = vertices
            .iter()
            .enumerate()
            .map(|(index, &vertex)| {
                if linear_indices.contains(&index) {
                    UIPathVertex {
                        color: crate::color::linear_to_srgb(vertex.color),
                        ..vertex
                    }
                } else {
                    vertex
                }
            })
            .collect();
        self.upload_path_vertices(gpu, pipeline, &encoded)
    }
}
