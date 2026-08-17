use std::sync::atomic::Ordering;

#[cfg(feature = "submit-validation")]
use acacia_rhi::collect_access_plan;
use acacia_rhi::{
    BufferDataLayout, BufferTextureCopyView, FrameOperation, GraphicsCapabilities,
    OrderedSubmission, RhiError, RhiResult, SubmissionCatalog, SubmissionId, TextureCopyView,
    TransferCommand, TransferPacket,
};

use crate::{
    descriptor_map::extent,
    device::{NativeBuffer, NativeTexture, WgpuDevice},
    formats::texture_aspect,
    passes::{encode_compute, encode_render},
};

fn validate_submission<'a>(
    submission: &OrderedSubmission,
    validation_context: impl FnOnce() -> (&'a GraphicsCapabilities, &'a dyn SubmissionCatalog),
) -> RhiResult<()> {
    #[cfg(feature = "submit-validation")]
    {
        let (capabilities, catalog) = validation_context();
        submission.validate(capabilities, catalog)?;
        // The discarded plan keeps the access walk honest until a backend consumes it.
        collect_access_plan(submission, catalog)?;
    }
    #[cfg(not(feature = "submit-validation"))]
    let _ = (submission, validation_context);
    Ok(())
}

impl WgpuDevice {
    pub(crate) fn submit_impl(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        self.check_lost()?;
        validate_submission(&submission, || (&self.info.capabilities, self))?;
        let mut submissions = self.submissions.lock();
        let mut stream = EncoderStream::new(&self.device, &self.queue, submission.label.as_deref());
        for command_packet in submission.packets {
            for operation in command_packet.operations {
                match operation {
                    FrameOperation::Transfer(packet) => {
                        self.encode_transfer(&mut stream, packet)?
                    }
                    FrameOperation::Compute(packet) => {
                        encode_compute(self, stream.encoder(), packet)?
                    }
                    FrameOperation::Render(packet) => {
                        encode_render(self, stream.encoder(), packet)?
                    }
                }
            }
        }
        let native_index = stream.finish();
        let id =
            SubmissionId::new(submissions.next_id).ok_or_else(|| RhiError::ResourceExhausted {
                reason: "submission identifier space is exhausted".into(),
            })?;
        submissions.next_id = submissions.next_id.checked_add(1).unwrap_or(0);
        submissions.latest_submitted = Some(id);
        submissions.native_indices.push_back((id, native_index));
        let completed = self.completed_submission.clone();
        self.queue.on_submitted_work_done(move || {
            completed.fetch_max(id.get(), Ordering::Release);
        });
        Ok(id)
    }

    fn encode_transfer(
        &self,
        stream: &mut EncoderStream<'_>,
        packet: TransferPacket,
    ) -> RhiResult<()> {
        for command in packet.commands {
            match command {
                TransferCommand::WriteBuffer {
                    buffer,
                    offset,
                    data,
                } => {
                    let native = self.buffers.lock().get_cloned(buffer)?;
                    stream.before_queue_write();
                    self.queue.write_buffer(&native.value, offset, &data);
                    stream.mark_queue_write();
                }
                TransferCommand::WriteTexture {
                    destination,
                    layout,
                    size,
                    data,
                } => {
                    let native = self.textures.lock().get_cloned(destination.texture)?;
                    stream.before_queue_write();
                    self.queue.write_texture(
                        texture_copy(&native, destination),
                        &data,
                        data_layout(layout),
                        extent(size),
                    );
                    stream.mark_queue_write();
                }
                TransferCommand::CopyBufferToBuffer {
                    source,
                    source_offset,
                    destination,
                    destination_offset,
                    size,
                } => {
                    let source = self.buffers.lock().get_cloned(source)?;
                    let destination = self.buffers.lock().get_cloned(destination)?;
                    stream.encoder().copy_buffer_to_buffer(
                        &source.value,
                        source_offset,
                        &destination.value,
                        destination_offset,
                        size,
                    );
                }
                TransferCommand::CopyBufferToTexture {
                    source,
                    destination,
                    size,
                } => {
                    let source_buffer = self.buffers.lock().get_cloned(source.buffer)?;
                    let destination_texture =
                        self.textures.lock().get_cloned(destination.texture)?;
                    stream.encoder().copy_buffer_to_texture(
                        buffer_copy(&source_buffer, source),
                        texture_copy(&destination_texture, destination),
                        extent(size),
                    );
                }
                TransferCommand::CopyTextureToBuffer {
                    source,
                    destination,
                    size,
                } => {
                    let source_texture = self.textures.lock().get_cloned(source.texture)?;
                    let destination_buffer = self.buffers.lock().get_cloned(destination.buffer)?;
                    stream.encoder().copy_texture_to_buffer(
                        texture_copy(&source_texture, source),
                        buffer_copy(&destination_buffer, destination),
                        extent(size),
                    );
                }
                TransferCommand::CopyTextureToTexture {
                    source,
                    destination,
                    size,
                } => {
                    let source_texture = self.textures.lock().get_cloned(source.texture)?;
                    let destination_texture =
                        self.textures.lock().get_cloned(destination.texture)?;
                    stream.encoder().copy_texture_to_texture(
                        texture_copy(&source_texture, source),
                        texture_copy(&destination_texture, destination),
                        extent(size),
                    );
                }
                TransferCommand::ClearBuffer {
                    buffer,
                    offset,
                    size,
                } => {
                    let native = self.buffers.lock().get_cloned(buffer)?;
                    stream.encoder().clear_buffer(&native.value, offset, size);
                }
                TransferCommand::ResolveQuerySet {
                    query_set,
                    first_query,
                    query_count,
                    destination,
                    destination_offset,
                } => {
                    let query = self.query_sets.lock().get_cloned(query_set)?;
                    let destination = self.buffers.lock().get_cloned(destination)?;
                    stream.encoder().resolve_query_set(
                        &query.value,
                        first_query..first_query + query_count,
                        &destination.value,
                        destination_offset,
                    );
                }
                TransferCommand::WriteTimestamp {
                    query_set,
                    query_index,
                } => {
                    let query = self.query_sets.lock().get_cloned(query_set)?;
                    stream.encoder().write_timestamp(&query.value, query_index);
                }
            }
        }
        Ok(())
    }
}

struct EncoderStream<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    label: Option<&'a str>,
    encoder: Option<wgpu::CommandEncoder>,
    last_submission: Option<wgpu::SubmissionIndex>,
    pending_write: bool,
}

impl<'a> EncoderStream<'a> {
    fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue, label: Option<&'a str>) -> Self {
        Self {
            device,
            queue,
            label,
            encoder: None,
            last_submission: None,
            pending_write: false,
        }
    }

    fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder.get_or_insert_with(|| {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: self.label })
        })
    }

    fn before_queue_write(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            self.last_submission = Some(self.queue.submit([encoder.finish()]));
            self.pending_write = false;
        }
    }

    fn mark_queue_write(&mut self) {
        self.pending_write = true;
    }

    fn finish(mut self) -> wgpu::SubmissionIndex {
        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()])
        } else if self.pending_write {
            self.queue.submit([])
        } else {
            self.last_submission
                .unwrap_or_else(|| self.queue.submit([]))
        }
    }
}

fn buffer_copy(
    buffer: &NativeBuffer,
    view: BufferTextureCopyView,
) -> wgpu::TexelCopyBufferInfo<'_> {
    wgpu::TexelCopyBufferInfo {
        buffer: &buffer.value,
        layout: data_layout(view.layout),
    }
}

fn texture_copy(texture: &NativeTexture, view: TextureCopyView) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        texture: &texture.value,
        mip_level: view.mip_level,
        origin: wgpu::Origin3d {
            x: view.origin.x,
            y: view.origin.y,
            z: view.origin.z,
        },
        aspect: texture_aspect(view.aspect),
    }
}

fn data_layout(value: BufferDataLayout) -> wgpu::TexelCopyBufferLayout {
    wgpu::TexelCopyBufferLayout {
        offset: value.offset,
        bytes_per_row: value.bytes_per_row,
        rows_per_image: value.rows_per_image,
    }
}

#[cfg(all(test, not(feature = "submit-validation")))]
mod tests {
    use acacia_rhi::{
        CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation, OrderedSubmission,
    };

    use super::validate_submission;

    #[test]
    fn invalid_submission_reaches_wgpu_when_submit_validation_is_disabled() {
        let submission = OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
                })],
            }],
        };

        validate_submission(&submission, || {
            panic!("disabled submit validation requested wgpu resources")
        })
        .expect("a dispatch without a pipeline passes the disabled submit validator");
    }
}
