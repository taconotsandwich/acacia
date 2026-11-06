use super::*;
use crate::BufferUsages;
use crate::api::{BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
use crate::buffer_store::{BufferDescriptor, BufferStore};
use crate::test_helpers::try_init_gpu;

fn layout_descriptor() -> BindGroupLayoutDescriptor<'static> {
    const ENTRIES: [BindGroupLayoutEntry; 1] = [BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }];
    BindGroupLayoutDescriptor {
        label: Some("test"),
        entries: &ENTRIES,
    }
}

#[test]
fn create_bind_group_with_buffer() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut store = BindGroupStore::new();
    let buffer = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "uniform",
            size: 64,
            usage: BufferUsages::UNIFORM,
        },
    );
    let layout = store.create_layout(&gpu, &layout_descriptor());
    assert!(
        store
            .create_group(
                &gpu,
                layout,
                &[BindGroupEntry::Buffer {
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
    let buffer = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "temp",
            size: 64,
            usage: BufferUsages::UNIFORM,
        },
    );
    buffers.destroy(buffer).unwrap();
    let layout = store.create_layout(&gpu, &layout_descriptor());
    assert!(
        store
            .create_group(
                &gpu,
                layout,
                &[BindGroupEntry::Buffer {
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
