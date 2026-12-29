//! A bitonic sort of keyed entries on the device, for every renderer that
//! orders its draws on the GPU.
//!
//! An entry is 1 to [`MAX_KEY_WORDS`] key words and then an index, packed
//! as consecutive `u32`s. Entries sort ascending by their key words, most
//! significant first, then by their index, so equal keys keep their index
//! order and the result is the same every frame.
//!
//! The caller writes the entries, filling every one past its live entries
//! with [`SORT_PADDING`] so they sort to the end; writes the passes of
//! [`KeyedSortLayout::passes`] into a uniform buffer, each at its own
//! dynamic offset; and records them with [`KeyedSort::encode`] after the
//! dispatch that wrote the entries. Kernels that write entries import
//! `shaders/render/sort_key.wgsl` for the key encodings.

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    ComputePass, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor,
    ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};
use bytemuck::{Pod, Zeroable};

/// The shader variant set the sort runs.
pub const KEYED_SORT_SHADER: &str = "keyed_sort";

/// The most key words an entry holds.
pub const MAX_KEY_WORDS: u32 = 4;

/// Every word of an unused entry, key and index alike, so it sorts last.
pub const SORT_PADDING: u32 = u32::MAX;

/// Threads per workgroup of `cs_step`.
const WORKGROUP_SIZE: u32 = 64;

/// Bytes of the uniform each pass binds.
const PASS_BYTES: u64 = std::mem::size_of::<KeyedSortPass>() as u64;

/// One compare-and-swap pass of the network (`SortPass` in
/// `keyed_sort.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub struct KeyedSortPass {
    /// j, k, the entry count and the key words.
    pub info: [u32; 4],
}

const _: () = assert!(PASS_BYTES == 16);

/// The shape of one sort's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyedSortLayout {
    count: u32,
    words: u32,
}

impl KeyedSortLayout {
    /// Room for `capacity` entries of `words` key words, rounded up to the
    /// power of two the network sorts.
    ///
    /// # Panics
    ///
    /// When `words` is not between 1 and [`MAX_KEY_WORDS`].
    pub fn new(capacity: u32, words: u32) -> Self {
        assert!(
            (1..=MAX_KEY_WORDS).contains(&words),
            "a sort key holds 1 to {MAX_KEY_WORDS} words, not {words}"
        );
        Self {
            count: capacity.max(1).next_power_of_two(),
            words,
        }
    }

    /// The entries the network sorts: the capacity rounded up to a power of
    /// two.
    pub fn count(self) -> u32 {
        self.count
    }

    /// Key words per entry.
    pub fn words(self) -> u32 {
        self.words
    }

    /// Bytes of one entry: its key words and its index.
    pub fn entry_bytes(self) -> u64 {
        u64::from(self.words + 1) * 4
    }

    /// Bytes of every entry.
    pub fn bytes(self) -> u64 {
        u64::from(self.count) * self.entry_bytes()
    }

    /// The network's passes, in the order they run.
    pub fn passes(self) -> Vec<KeyedSortPass> {
        let mut passes = Vec::new();
        let mut k = 1;
        while k < self.count {
            k *= 2;
            let mut j = k / 2;
            while j > 0 {
                passes.push(KeyedSortPass {
                    info: [j, k, self.count, self.words],
                });
                j /= 2;
            }
        }
        passes
    }
}

/// The sort's pipeline and the layout of its bind groups.
pub struct KeyedSort {
    layout: BindGroupLayout,
    step: ComputePipeline,
}

impl KeyedSort {
    /// Builds the sort from the baked [`KEYED_SORT_SHADER`] package.
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let package = shaders.package(&VariantKey::new(KEYED_SORT_SHADER, BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.keyed_sort"),
            package,
        })?;
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: Some(PASS_BYTES),
                    },
                ),
                entry(
                    1,
                    BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ])
            .with_label("acacia.keyed_sort.layout"),
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.keyed_sort"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let step = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("acacia.keyed_sort.step"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_step"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        Ok(Self { layout, step })
    }

    /// A bind group sorting `entries` with the passes `passes` holds, read
    /// at the dynamic offsets [`encode`](Self::encode) is given.
    pub fn bind_group(
        &self,
        gpu: &GpuDevice,
        passes: &Buffer,
        entries: &Buffer,
        lifetime: acacia_rhi::BindGroupLifetime,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("acacia.keyed_sort.bind_group"),
            layout: &self.layout,
            lifetime,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: passes,
                        offset: 0,
                        size: Some(PASS_BYTES),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: entries.as_entire_binding(),
                },
            ],
        })
    }

    /// Records the passes at `offsets`, in order, over the entries of a sort
    /// shaped like `layout`.
    pub fn encode(&self, pass: &mut ComputePass<'_>, group: &BindGroup, layout: KeyedSortLayout, offsets: &[u32]) {
        pass.set_pipeline(&self.step);
        let workgroups = layout.count.div_ceil(WORKGROUP_SIZE);
        for &offset in offsets {
            pass.set_bind_group(0, group, &[offset]);
            pass.dispatch_workgroups(workgroups, 1, 1);
        }
    }
}

#[cfg(test)]
#[path = "tests/keyed_sort/mod.rs"]
mod tests;
