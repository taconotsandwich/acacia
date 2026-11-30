//! Named emission spot checks: single sets of the real engine corpus keep
//! their entry points and bind-layout reflection through MSL and SPIR-V.
//! Each check emits only the registry that owns its set.

use acacia_shader_aot::{
    BindingArraySize, BindingType, EmissionReport, EmitTarget, EntryPointStage, TextureSampleType,
    TextureViewDimension, emit_registries,
};
use acacia_shader_groups::ShaderRegistry;
use acacia_shader_test_support::{binding_at, find_reflection};

/// Emit one engine registry for `targets`.
fn emit_registry(crate_name: &str, targets: &[EmitTarget]) -> EmissionReport {
    let mut registry = ShaderRegistry::default();
    acacia_rendering3d_shader_aot::register(&mut registry);
    let registry = registry
        .registries
        .iter()
        .find(|(name, _)| *name == crate_name)
        .unwrap_or_else(|| panic!("{crate_name} must be registered"));
    emit_registries(std::slice::from_ref(registry), targets).unwrap_or_else(|e| panic!("{e}"))
}

/// Named spot-check: the acacia-render3d `gpu_cull` compute set. The HAS_HIZ
/// define conditionally declares the hi-z pyramid storage buffer; the plain
/// variant must not carry it.
#[test]
fn gpu_cull_reflection_tracks_conditional_hiz_binding() {
    let report = emit_registry("acacia-render3d", &[EmitTarget::SpirV]);

    let hiz = find_reflection!(&report, "gpu_cull", &["HAS_HIZ"]);
    assert_eq!(hiz.crate_name, "acacia-render3d");

    let params = binding_at!(hiz, 0, 0);
    assert_eq!(params.visibility, vec![EntryPointStage::Compute]);
    assert_eq!(params.count, None);
    assert!(
        matches!(
            params.ty,
            BindingType::UniformBuffer {
                min_binding_size: Some(_)
            }
        ),
        "CullParams must reflect as a sized uniform buffer, got {:?}",
        params.ty
    );

    let instances = binding_at!(hiz, 0, 1);
    assert!(
        matches!(
            instances.ty,
            BindingType::StorageBuffer {
                read_only: true,
                min_binding_size: Some(_)
            }
        ),
        "instances must be a read-only storage buffer, got {:?}",
        instances.ty
    );

    let indirect = binding_at!(hiz, 0, 2);
    assert!(
        matches!(
            indirect.ty,
            BindingType::StorageBuffer {
                read_only: false,
                ..
            }
        ),
        "indirect_args must be read-write, got {:?}",
        indirect.ty
    );

    let pyramid = binding_at!(hiz, 0, 4);
    assert_eq!(pyramid.visibility, vec![EntryPointStage::Compute]);
    assert!(
        matches!(
            pyramid.ty,
            BindingType::StorageBuffer {
                read_only: true,
                ..
            }
        ),
        "hiz_pyramid must be a read-only storage buffer, got {:?}",
        pyramid.ty
    );

    assert_eq!(hiz.entry_points.len(), 1);
    assert_eq!(hiz.entry_points[0].stage, EntryPointStage::Compute);
    assert_eq!(hiz.entry_points[0].workgroup_size, Some([64, 1, 1]));

    let plain = find_reflection!(&report, "gpu_cull", &[]);
    let group0 = plain
        .groups
        .iter()
        .find(|g| g.group == 0)
        .expect("gpu_cull group 0");
    assert!(
        group0.entries.iter().all(|e| e.binding != 4),
        "plain gpu_cull must not declare the hi-z binding"
    );
}

/// Named spot-check: the acacia-material `lit_forward` material group and
/// the bindless texture array of its GPU-driven variant.
#[test]
fn lit_forward_reflection_shapes_material_group() {
    let report = emit_registry("acacia-material", &[EmitTarget::SpirV]);

    let lit = find_reflection!(&report, "lit_forward", &[]);
    assert_eq!(lit.crate_name, "acacia-material");

    let uniforms = binding_at!(lit, 3, 0);
    assert!(
        matches!(
            uniforms.ty,
            BindingType::UniformBuffer {
                min_binding_size: Some(_)
            }
        ),
        "LitMaterialUniforms must reflect as a sized uniform buffer, got {:?}",
        uniforms.ty
    );

    let base_color = binding_at!(lit, 3, 1);
    assert_eq!(
        base_color.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Float,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        }
    );
    assert_eq!(base_color.count, None);

    let sampler = binding_at!(lit, 3, 2);
    assert_eq!(sampler.ty, BindingType::Sampler { comparison: false });

    let bindless = find_reflection!(
        &report,
        "lit_forward",
        &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
    );
    let textures = binding_at!(bindless, 3, 0);
    assert_eq!(
        textures.count,
        Some(BindingArraySize::Dynamic),
        "bindless texture array is runtime-sized (layout picks the count)"
    );
    assert_eq!(
        textures.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Float,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        }
    );
    let material_params = binding_at!(bindless, 3, 2);
    assert!(
        matches!(
            material_params.ty,
            BindingType::StorageBuffer {
                read_only: true,
                ..
            }
        ),
        "bindless material params must be a read-only storage buffer, got {:?}",
        material_params.ty
    );
}
