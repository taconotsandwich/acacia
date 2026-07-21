use acacia_ecs::Resource;

use crate::api::{ShaderArtifactPackage, ShaderModule, ShaderModuleDescriptor};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::ShaderModuleHandle;
use crate::slot_map::SlotMap;

pub struct ShaderModuleStore {
    slots: SlotMap<ShaderModule>,
}

impl Resource for ShaderModuleStore {}

impl ShaderModuleStore {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("shader_module"),
        }
    }

    pub fn create(
        &mut self,
        gpu: &GpuDevice,
        label: &str,
        package: &ShaderArtifactPackage,
    ) -> Result<ShaderModuleHandle, GpuError> {
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some(label),
            package,
        })?;
        Ok(self.slots.insert(module))
    }

    pub fn get(&self, handle: ShaderModuleHandle) -> Result<&ShaderModule, GpuError> {
        self.slots.get(handle)
    }

    pub fn destroy(&mut self, handle: ShaderModuleHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?.destroy();
        Ok(())
    }
}

impl Default for ShaderModuleStore {
    fn default() -> Self {
        Self::new()
    }
}
