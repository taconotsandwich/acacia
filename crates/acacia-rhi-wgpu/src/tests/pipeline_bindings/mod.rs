use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, SamplerBindingType,
    ShaderBindingArray, ShaderBindingType, ShaderStage, ShaderStages,
};

use crate::{
    pipeline_bindings::validate_shader_bindings,
    pipeline_shader::test_shader_stage,
    shader_reflection::{ShaderBinding, ShaderBindingKey, ShaderEntryInterface},
};

fn stage() -> crate::pipeline_shader::PreparedShaderStage {
    stage_with_array(ShaderBindingArray::Fixed(4))
}

fn stage_with_array(array: ShaderBindingArray) -> crate::pipeline_shader::PreparedShaderStage {
    test_shader_stage(ShaderEntryInterface {
        bindings: vec![
            ShaderBinding {
                key: ShaderBindingKey { group: 0, binding: 2 },
                array: ShaderBindingArray::None,
                ty: ShaderBindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    minimum_size: 64,
                },
            },
            ShaderBinding {
                key: ShaderBindingKey { group: 0, binding: 7 },
                array,
                ty: ShaderBindingType::Sampler { comparison: false },
            },
        ],
        sampling_pairs: Vec::new(),
        workgroup_size: [0; 3],
        workgroup_memory_size: 0,
    })
}

fn layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: None,
        entries: vec![
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 7,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Sampler(SamplerBindingType::NonFiltering),
                count: Some(4),
            },
        ],
    }
}

#[test]
fn exact_shader_binding_abi_returns_late_buffer_size_requirements() {
    let stage = stage();
    let layout = layout();
    let requirements = validate_shader_bindings("test pipeline", &[&layout], &[(&stage, ShaderStage::Compute)])
        .expect("exact ABI is valid");
    assert_eq!(requirements.len(), 2);
    assert_eq!(requirements[0].minimum_buffer_size, Some(64));
}

#[test]
fn shader_binding_abi_accepts_a_layout_visibility_superset() {
    let stage = stage();
    let mut broad = layout();
    let all_stages = ShaderStages::VERTEX | ShaderStages::FRAGMENT | ShaderStages::COMPUTE;
    broad.entries[0].visibility = all_stages;
    broad.entries[1].visibility = all_stages;

    validate_shader_bindings("test pipeline", &[&broad], &[(&stage, ShaderStage::Compute)])
        .expect("a physical layout may expose a binding to more shader stages");
}

#[test]
fn runtime_sized_shader_binding_array_uses_the_layout_capacity() {
    let stage = stage_with_array(ShaderBindingArray::Runtime);
    let layout = layout();

    validate_shader_bindings("test pipeline", &[&layout], &[(&stage, ShaderStage::Compute)])
        .expect("the physical layout supplies a runtime-sized binding array capacity");
}

#[test]
fn shader_binding_abi_accepts_unused_layout_bindings_and_groups() {
    let stage = stage();
    let mut first = layout();
    first.entries.push(BindGroupLayoutEntry {
        binding: 9,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::NonFiltering),
        count: None,
    });
    let unused = BindGroupLayoutDescriptor {
        label: None,
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX,
            ty: BindingType::Sampler(SamplerBindingType::NonFiltering),
            count: None,
        }],
    };

    validate_shader_bindings("test pipeline", &[&first, &unused], &[(&stage, ShaderStage::Compute)])
        .expect("pipeline layouts may expose bindings unused by a shader variant");
}

#[test]
fn shader_binding_abi_rejects_visibility_type_and_count_drift() {
    let stage = stage();
    let mut changed = layout();
    changed.entries[0].visibility = ShaderStages::VERTEX;
    assert!(validate_shader_bindings("test pipeline", &[&changed], &[(&stage, ShaderStage::Compute)]).is_err());

    changed = layout();
    changed.entries[0].ty = BindingType::Buffer {
        ty: BufferBindingType::Storage { read_only: true },
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    assert!(validate_shader_bindings("test pipeline", &[&changed], &[(&stage, ShaderStage::Compute)]).is_err());

    changed = layout();
    changed.entries[1].count = Some(3);
    assert!(validate_shader_bindings("test pipeline", &[&changed], &[(&stage, ShaderStage::Compute)]).is_err());
}

#[test]
fn shader_binding_abi_rejects_storage_texture_format_mismatch_when_dimension_matches() {
    let stage = test_shader_stage(ShaderEntryInterface {
        bindings: vec![ShaderBinding {
            key: ShaderBindingKey { group: 0, binding: 0 },
            array: ShaderBindingArray::None,
            ty: ShaderBindingType::StorageTexture {
                access: acacia_rhi::StorageTextureAccess::WriteOnly,
                format: acacia_rhi::TextureFormat::Rgba8Unorm,
                view_dimension: acacia_rhi::TextureViewDimension::D2,
            },
        }],
        sampling_pairs: Vec::new(),
        workgroup_size: [0; 3],
        workgroup_memory_size: 0,
    });
    let mismatched = BindGroupLayoutDescriptor {
        label: None,
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::StorageTexture {
                access: acacia_rhi::StorageTextureAccess::WriteOnly,
                format: acacia_rhi::TextureFormat::R32Float,
                view_dimension: acacia_rhi::TextureViewDimension::D2,
            },
            count: None,
        }],
    };
    assert!(validate_shader_bindings("test pipeline", &[&mismatched], &[(&stage, ShaderStage::Compute)]).is_err());
}
