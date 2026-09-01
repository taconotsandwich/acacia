use acacia_gpu::{BufferHandle, BufferStore, FrameUploadBatch, GpuError};

#[derive(Default)]
pub(crate) struct UploadSnapshot {
    bytes: Vec<u8>,
    initialized: bool,
}

impl UploadSnapshot {
    pub(crate) fn update(&mut self, data: &[u8]) -> bool {
        if self.initialized && self.bytes == data {
            return false;
        }

        self.bytes.clear();
        self.bytes.extend_from_slice(data);
        self.initialized = true;
        true
    }

    pub(crate) fn queue_if_changed(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        buffer: BufferHandle,
        offset: u64,
        data: &[u8],
    ) -> Result<bool, GpuError> {
        if self.initialized && self.bytes == data {
            return Ok(false);
        }

        uploads.write(buffers, buffer, offset, data)?;
        self.update(data);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_reports_only_byte_changes() {
        let mut snapshot = UploadSnapshot::default();

        assert!(snapshot.update(&[]));
        assert!(!snapshot.update(&[]));
        assert!(snapshot.update(&[1, 2, 3]));
        assert!(!snapshot.update(&[1, 2, 3]));
        assert!(snapshot.update(&[1, 2, 4]));
    }
}
