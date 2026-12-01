use acacia_ecs::Resource;
use acacia_rhi::{BufferDescriptor, BufferUsages};

use crate::api::{Buffer, BufferInitDescriptor};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::GpuBufferId;
use crate::slot_map::SlotMap;

pub struct BufferStore {
    slots: SlotMap<Buffer>,
}

impl Resource for BufferStore {}

impl BufferStore {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("buffer"),
        }
    }

    pub fn create(&mut self, gpu: &GpuDevice, desc: &BufferDescriptor) -> GpuBufferId {
        let buffer = gpu.create_buffer(desc).expect("validated Acacia buffer descriptor");
        self.slots.insert(buffer)
    }

    pub fn create_init(&mut self, gpu: &GpuDevice, label: &str, data: &[u8], usage: BufferUsages) -> GpuBufferId {
        let buffer = gpu
            .create_buffer_init(&BufferInitDescriptor {
                label: Some(label),
                contents: data,
                usage,
            })
            .expect("validated Acacia initialized buffer descriptor");
        self.slots.insert(buffer)
    }

    pub fn write(&self, gpu: &GpuDevice, handle: GpuBufferId, offset: u64, data: &[u8]) -> Result<(), GpuError> {
        let buffer = self.slots.get(handle)?;
        gpu.write_buffer(buffer, offset, data)?;
        Ok(())
    }

    pub fn get(&self, handle: GpuBufferId) -> Result<&Buffer, GpuError> {
        self.slots.get(handle)
    }

    pub fn destroy(&mut self, handle: GpuBufferId) -> Result<(), GpuError> {
        self.slots.remove(handle)?.destroy();
        Ok(())
    }

    pub fn release_handle(&mut self, handle: GpuBufferId) -> Result<(), GpuError> {
        self.slots.remove(handle)?;
        Ok(())
    }
}

impl Default for BufferStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/buffer_store/mod.rs"]
mod tests;
