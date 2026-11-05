use acacia_ecs::Resource;

use crate::BufferUsages;
use crate::api::{Buffer, BufferDescriptor as DeviceBufferDescriptor, BufferInitDescriptor};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::BufferHandle;
use crate::slot_map::SlotMap;

pub struct BufferDescriptor<'a> {
    pub label: &'a str,
    pub size: u64,
    pub usage: BufferUsages,
}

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

    pub fn create(&mut self, gpu: &GpuDevice, desc: &BufferDescriptor<'_>) -> BufferHandle {
        let buffer = gpu
            .create_buffer(&DeviceBufferDescriptor {
                label: Some(desc.label),
                size: desc.size,
                usage: desc.usage,
            })
            .expect("validated Acacia buffer descriptor");
        self.slots.insert(buffer)
    }

    pub fn create_init(
        &mut self,
        gpu: &GpuDevice,
        label: &str,
        data: &[u8],
        usage: BufferUsages,
    ) -> BufferHandle {
        let buffer = gpu
            .create_buffer_init(&BufferInitDescriptor {
                label: Some(label),
                contents: data,
                usage,
            })
            .expect("validated Acacia initialized buffer descriptor");
        self.slots.insert(buffer)
    }

    pub fn write(
        &self,
        gpu: &GpuDevice,
        handle: BufferHandle,
        offset: u64,
        data: &[u8],
    ) -> Result<(), GpuError> {
        let buffer = self.slots.get(handle)?;
        gpu.write_buffer(buffer, offset, data)?;
        Ok(())
    }

    pub fn get(&self, handle: BufferHandle) -> Result<&Buffer, GpuError> {
        self.slots.get(handle)
    }

    pub fn destroy(&mut self, handle: BufferHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?.destroy();
        Ok(())
    }

    pub fn release_handle(&mut self, handle: BufferHandle) -> Result<(), GpuError> {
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
