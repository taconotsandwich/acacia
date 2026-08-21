use super::{BindingType, BufferBindingType, ShaderStages};

#[test]
fn stage_flags_are_independent() {
    let stages = ShaderStages::VERTEX | ShaderStages::FRAGMENT;
    assert!(stages.contains(ShaderStages::VERTEX));
    assert!(!stages.contains(ShaderStages::COMPUTE));
}

#[test]
fn storage_binding_records_mutability() {
    let binding = BindingType::Buffer {
        ty: BufferBindingType::Storage { read_only: true },
        has_dynamic_offset: false,
        min_binding_size: Some(64),
    };
    assert!(matches!(
        binding,
        BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            ..
        }
    ));
}
