use acacia_rhi::validation::{BoundBufferSizes, DynamicBinding};

use super::*;
use crate::macos::resources::{NativeBindGroup, NativeBinding};

#[test]
fn native_bind_group_projects_logical_buffer_facts() {
    let layout = BindGroupLayoutHandle::from_parts(2, 3).unwrap();
    let buffer = BufferHandle::from_parts(5, 7).unwrap();
    let native = NativeBindGroup {
        layout,
        native_entries: Arc::from(Vec::<NativeBinding>::new()),
        entries: Arc::from(Vec::<BindGroupEntry>::new()),
        buffers: vec![buffer],
        dynamic_bindings: vec![DynamicBinding {
            binding: 4,
            base_offset: 16,
            binding_size: 64,
            buffer_size: 256,
            alignment: 16,
        }],
        buffer_sizes: vec![BoundBufferSizes {
            binding: 4,
            sizes: vec![64],
        }],
    };

    let resolved = resolved_bind_group(&native);
    assert_eq!(resolved.layout, layout);
    assert_eq!(resolved.buffers, [buffer]);
    assert_eq!(resolved.dynamic_bindings, native.dynamic_bindings);
    assert_eq!(resolved.buffer_sizes, native.buffer_sizes);
}
