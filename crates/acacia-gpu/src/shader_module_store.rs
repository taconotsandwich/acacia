use acacia_ecs::Resource;

use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::ShaderModuleHandle;
use crate::slot_map::SlotMap;

pub struct ShaderModuleStore {
    slots: SlotMap<wgpu::ShaderModule>,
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
        source: &str,
    ) -> Result<ShaderModuleHandle, GpuError> {
        let _guard = gpu.error_scope_lock();

        gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);

        let module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });

        if let Some(err) = pollster::block_on(gpu.device().pop_error_scope()) {
            return Err(GpuError::ShaderCompilation(format!("{err}")));
        }

        Ok(self.slots.insert(module))
    }

    pub fn get(&self, handle: ShaderModuleHandle) -> Result<&wgpu::ShaderModule, GpuError> {
        self.slots.get(handle)
    }

    pub fn destroy(&mut self, handle: ShaderModuleHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?;
        Ok(())
    }
}

impl Default for ShaderModuleStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn create_valid_shader() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = ShaderModuleStore::new();
        let source = r#"
            @vertex
            fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
                return vec4<f32>(0.0, 0.0, 0.0, 1.0);
            }
        "#;
        let result = store.create(gpu, "test", source);
        assert!(result.is_ok());
    }

    #[test]
    fn invalid_wgsl_returns_error() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = ShaderModuleStore::new();
        let result = store.create(gpu, "bad", "this is not valid wgsl");
        assert!(result.is_err());
        if let Err(GpuError::ShaderCompilation(msg)) = result {
            assert!(!msg.is_empty());
        } else {
            panic!("expected ShaderCompilation error");
        }
    }

    #[test]
    fn destroy_shader_stale_handle() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = ShaderModuleStore::new();
        let source = r#"
            @vertex
            fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
                return vec4<f32>(0.0, 0.0, 0.0, 1.0);
            }
        "#;
        let handle = store.create(gpu, "test", source).unwrap();
        store.destroy(handle).unwrap();
        assert!(store.get(handle).is_err());
    }
}
