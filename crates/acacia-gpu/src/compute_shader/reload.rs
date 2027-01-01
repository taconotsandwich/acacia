//! Loading a shader asset's next version into a live compute shader.

use acacia_core::AssetId;

use crate::bind_group_store::BindGroupStore;
use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::GpuShaderModuleId;
use crate::pipeline_cache::PipelineCache;
use crate::shader_module_store::ShaderModuleStore;

use super::{ComputeShaderEntry, ComputeShaderHandle, ComputeShaderPackage, ComputeShaderRegistry};

/// The stores that hold what a compute shader owns on the GPU.
pub struct ComputeShaderStores<'a> {
    pub shader_modules: &'a mut ShaderModuleStore,
    pub bind_groups: Option<&'a mut BindGroupStore>,
    pub buffers: Option<&'a mut BufferStore>,
    pub pipelines: Option<&'a mut PipelineCache>,
}

impl ComputeShaderRegistry {
    /// Say which shader asset `handle` is from, whose next version
    /// [`Self::reload_package`] takes.
    pub fn set_source(&mut self, handle: ComputeShaderHandle, source: AssetId) {
        if let Some(entry) = self.get_mut(handle) {
            entry.source = Some(source);
        }
    }

    /// Every live shader that is from an asset, with that asset.
    pub fn sources(&self) -> Vec<(ComputeShaderHandle, AssetId)> {
        self.shaders
            .iter()
            .filter_map(|(handle, entry)| Some((handle, entry.source?)))
            .collect()
    }

    /// Replace the package of shader `handle` with `package`, the next version
    /// of its asset, and free the GPU objects of the old one.
    ///
    /// Kernels and inputs that scripts hold stay good: each finds the kernel
    /// or input of its name in `package`. A value or resource that was set
    /// stays set when its input keeps its kind and size. False, doing
    /// nothing, when `handle` names no live shader. An error leaves the old
    /// package in place.
    pub fn reload_package(
        &mut self,
        handle: ComputeShaderHandle,
        package: ComputeShaderPackage,
        gpu: &GpuDevice,
        stores: ComputeShaderStores<'_>,
    ) -> Result<bool, GpuError> {
        if self.get(handle).is_none() {
            return Ok(false);
        }
        let module = stores.shader_modules.create(gpu, "compute_shader", package.shader())?;
        if let Some(old) = self.replace_package(handle, package, Some(module)) {
            old.free_gpu_objects(
                Some(stores.shader_modules),
                stores.bind_groups,
                stores.buffers,
                stores.pipelines,
            );
        }
        Ok(true)
    }

    /// Put `package` in the entry of `handle`, carrying over its slots and
    /// what was set, and return the old entry.
    pub(super) fn replace_package(
        &mut self,
        handle: ComputeShaderHandle,
        package: ComputeShaderPackage,
        module: Option<GpuShaderModuleId>,
    ) -> Option<ComputeShaderEntry> {
        let entry = self.shaders.get_mut(handle).ok()?;
        let fresh = ComputeShaderEntry::new(package, entry.source, module);
        let mut old = std::mem::replace(entry, fresh);

        entry.kernel_names = std::mem::take(&mut old.kernel_names);
        entry.input_names = std::mem::take(&mut old.input_names);
        entry.name_slots();

        for (name, &(offset, size)) in &entry.uniforms {
            if let Some(&(old_offset, old_size)) = old.uniforms.get(name)
                && old_size == size
            {
                entry.uniform_data[offset..offset + size]
                    .copy_from_slice(&old.uniform_data[old_offset..old_offset + size]);
            }
        }
        for layout in &entry.storage_buffer_layouts {
            if let Some(buffer) = old.buffer_bindings.remove(&layout.name) {
                entry.buffer_bindings.insert(layout.name.clone(), buffer);
            }
        }
        for layout in &entry.texture_layouts {
            if let Some(binding) = old.texture_bindings.remove(&layout.name) {
                entry.texture_bindings.insert(layout.name.clone(), binding);
            }
        }
        for layout in &entry.storage_texture_layouts {
            if old
                .storage_texture_layouts
                .iter()
                .any(|before| before.name == layout.name && before.format == layout.format)
                && let Some(texture) = old.storage_texture_bindings.remove(&layout.name)
            {
                entry.storage_texture_bindings.insert(layout.name.clone(), texture);
            }
        }

        let bound = &entry.texture_bindings;
        self.pending_asset_queue
            .retain(|(queued, name)| *queued != handle || bound.contains_key(name));
        for (_, binding) in old.texture_bindings.drain() {
            if binding.owns_resolved
                && let Some(texture) = binding.resolved
            {
                self.retired_textures.push(texture);
            }
        }
        Some(old)
    }
}
