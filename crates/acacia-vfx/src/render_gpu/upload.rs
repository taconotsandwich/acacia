/// A streamed upload and the copy selected for this frame's bindings.
struct FrameUpload {
    stream: acacia_gpu::StreamedBuffer,
    buffer: acacia_gpu::api::Buffer,
    copy: (usize, u64),
}

impl FrameUpload {
    fn new(
        gpu: &GpuDevice,
        label: &'static str,
        usage: acacia_gpu::api::BufferUsages,
        initial: &[u8],
    ) -> Result<Self, GpuError> {
        let stream = acacia_gpu::StreamedBuffer::new(label, usage);
        let (buffer, index, generation) = stream.upload_indexed(gpu, initial)?;
        Ok(Self {
            stream,
            buffer,
            copy: (index, generation),
        })
    }

    fn upload(&mut self, gpu: &GpuDevice, bytes: &[u8]) -> Result<(), GpuError> {
        let (buffer, index, generation) = self.stream.upload_indexed(gpu, bytes)?;
        self.buffer = buffer;
        self.copy = (index, generation);
        Ok(())
    }
}
