use super::*;
use crate::test_helpers::try_init_gpu;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    ShaderStages,
};

fn layout_descriptor() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }])
    .with_label("test")
}

#[test]
fn create_bind_group_with_buffer() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut store = BindGroupStore::new();
    let buffer = buffers.create(&gpu, &BufferDescriptor::labeled("uniform", 64, BufferUsages::UNIFORM));
    let layout = store.create_layout(&gpu, &layout_descriptor());
    assert!(
        store
            .create_group(
                &gpu,
                layout,
                &[CachedBindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                &buffers,
                &textures,
                &samplers,
            )
            .is_ok()
    );
}

#[test]
fn invalid_buffer_handle_returns_error() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut store = BindGroupStore::new();
    let buffer = buffers.create(&gpu, &BufferDescriptor::labeled("temp", 64, BufferUsages::UNIFORM));
    buffers.destroy(buffer).unwrap();
    let layout = store.create_layout(&gpu, &layout_descriptor());
    assert!(
        store
            .create_group(
                &gpu,
                layout,
                &[CachedBindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                &buffers,
                &textures,
                &samplers,
            )
            .is_err()
    );
}
