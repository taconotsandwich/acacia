use acacia_gpu::{GpuDevice, GpuError, api};

use crate::{UiPathVertex, UiPipelineRes};

#[derive(Default)]
pub struct UiPathGpuBuffer {
    buffer: Option<api::Buffer>,
    pub group: Option<api::BindGroup>,
    capacity: usize,
    bound_layout: Option<api::BindGroupLayout>,
    bytes: Vec<u8>,
}

impl UiPathGpuBuffer {
    pub(super) fn buffer(&self) -> Option<&api::Buffer> {
        self.buffer.as_ref()
    }

    pub(super) fn upload(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UiPipelineRes,
        view: &api::Buffer,
        vertices: &[UiPathVertex],
    ) -> Result<(), GpuError> {
        if vertices.is_empty() {
            return Ok(());
        }
        let grow = vertices.len() > self.capacity;
        if grow {
            self.capacity = vertices.len().next_power_of_two();
            self.buffer = Some(super::frame::frame_buffer(
                gpu,
                "ui_path_buffer",
                (self.capacity * std::mem::size_of::<UiPathVertex>()) as u64,
                acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
            )?);
            self.bytes.clear();
        }
        let buffer = self.buffer.as_ref().expect("path vertices allocated");
        if grow || self.group.is_none() || self.bound_layout.as_ref() != Some(&pipeline.view_bg_layout) {
            self.group = Some(gpu.create_bind_group(&api::BindGroupDescriptor {
                label: Some("ui_path_bg"),
                layout: &pipeline.view_bg_layout,
                entries: &[
                    api::BindGroupEntry {
                        binding: 0,
                        resource: api::BindingResource::Buffer(api::BufferBinding {
                            buffer: view,
                            offset: 0,
                            size: {
                                let size = super::VIEW_MATRIX_SIZE;
                                (size > 0).then_some(size)
                            },
                        }),
                    },
                    api::BindGroupEntry {
                        binding: 1,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })?);
            self.bound_layout = Some(pipeline.view_bg_layout.clone());
        }
        let bytes = bytemuck::cast_slice(vertices);
        if self.bytes != bytes {
            gpu.write_buffer(buffer, 0, bytes)?;
            self.bytes.clear();
            self.bytes.extend_from_slice(bytes);
        }
        Ok(())
    }
}

impl super::UiGpuBuffers {
    pub fn upload_path_vertices(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UiPipelineRes,
        vertices: &[UiPathVertex],
    ) -> Result<(), GpuError> {
        let frame = self.frames.current_mut();
        let Some(view) = &frame.view_buffer else {
            return Ok(());
        };
        frame.path.upload(gpu, pipeline, view, vertices)
    }
}
