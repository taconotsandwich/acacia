//! Named emission spot checks: single sets of the real engine corpus keep
//! their entry points and bind-layout reflection through MSL and SPIR-V.
//! Each check emits only the registry that owns its set.

use std::collections::BTreeSet;

use acacia_shader_aot::{
    BindingArraySize, BindingType, ENGINE_SHADER_REGISTRIES, EmissionReport, EmitTarget,
    EntryPointStage, ReflectedBinding, TextureSampleType, TextureViewDimension, VariantReflection,
    emit_registries,
};

/// Emit one engine registry for `targets`.
fn emit_registry(crate_name: &str, targets: &[EmitTarget]) -> EmissionReport {
    let registry = ENGINE_SHADER_REGISTRIES
        .iter()
        .find(|(name, _)| *name == crate_name)
        .unwrap_or_else(|| panic!("{crate_name} must be registered"));
    emit_registries(std::slice::from_ref(registry), targets).unwrap_or_else(|e| panic!("{e}"))
}

fn find_reflection<'a>(
    report: &'a EmissionReport,
    set_name: &str,
    defines: &[&str],
) -> &'a VariantReflection {
    let defines: BTreeSet<String> = defines.iter().map(|s| s.to_string()).collect();
    report
        .reflections
        .iter()
        .find(|r| r.set_name == set_name && r.defines == defines)
        .unwrap_or_else(|| panic!("no reflection for set '{set_name}' with defines {defines:?}"))
}

fn binding_at(reflection: &VariantReflection, group: u32, binding: u32) -> &ReflectedBinding {
    reflection
        .groups
        .iter()
        .find(|g| g.group == group)
        .unwrap_or_else(|| panic!("{}: no group {group}", reflection.set_name))
        .entries
        .iter()
        .find(|e| e.binding == binding)
        .unwrap_or_else(|| {
            panic!(
                "{}: no @group({group}) @binding({binding})",
                reflection.set_name
            )
        })
}

/// Named spot-check: the acacia-post `color_grading` set keeps its three
/// WGSL entry points in the emitted MSL.
#[test]
fn color_grading_msl_contains_its_entry_points() {
    let report = emit_registry("acacia-post", &[EmitTarget::Msl]);
    let artifact = report
        .artifacts
        .iter()
        .find(|a| a.set_name == "color_grading")
        .expect("color_grading must be in the corpus");
    assert_eq!(artifact.crate_name, "acacia-post");

    let names: BTreeSet<&str> = artifact
        .entry_points
        .iter()
        .map(|ep| ep.name.as_str())
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["vs_main", "fs_grade", "fs_copy"]),
        "color_grading WGSL entry points"
    );
    assert!(
        artifact
            .entry_points
            .iter()
            .any(|ep| ep.stage == EntryPointStage::Vertex)
    );

    let source = std::str::from_utf8(&artifact.bytes).expect("MSL must be UTF-8");
    for ep in &artifact.entry_points {
        assert!(
            source.contains(&ep.emitted_name),
            "MSL missing '{}'",
            ep.emitted_name
        );
    }
}

/// Named spot-check: the acacia-render3d `gpu_cull` compute set. The HAS_HIZ
/// define conditionally declares the hi-z pyramid storage buffer; the plain
/// variant must not carry it.
#[test]
fn gpu_cull_reflection_tracks_conditional_hiz_binding() {
    let report = emit_registry("acacia-render3d", &[EmitTarget::SpirV]);

    let hiz = find_reflection(&report, "gpu_cull", &["HAS_HIZ"]);
    assert_eq!(hiz.crate_name, "acacia-render3d");

    let params = binding_at(hiz, 0, 0);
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

    let instances = binding_at(hiz, 0, 1);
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

    let indirect = binding_at(hiz, 0, 2);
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

    let pyramid = binding_at(hiz, 0, 4);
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

    let plain = find_reflection(&report, "gpu_cull", &[]);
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

    let lit = find_reflection(&report, "lit_forward", &[]);
    assert_eq!(lit.crate_name, "acacia-material");

    let uniforms = binding_at(lit, 3, 0);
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

    let base_color = binding_at(lit, 3, 1);
    assert_eq!(
        base_color.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Float,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        }
    );
    assert_eq!(base_color.count, None);

    let sampler = binding_at(lit, 3, 2);
    assert_eq!(sampler.ty, BindingType::Sampler { comparison: false });

    let bindless = find_reflection(
        &report,
        "lit_forward",
        &["BINDLESS", "GPU_DRIVEN_INSTANCING"],
    );
    let textures = binding_at(bindless, 3, 0);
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
    let material_params = binding_at(bindless, 3, 2);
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

/// Named spot-check: the acacia-post `depth_copy` compute set reads scene
/// depth as a depth texture and writes a storage texture; the sample type,
/// format and access must survive reflection.
#[test]
fn depth_copy_reflection_carries_storage_texture_format() {
    let report = emit_registry("acacia-post", &[EmitTarget::SpirV]);

    let depth_copy = find_reflection(&report, "depth_copy", &[]);
    assert_eq!(depth_copy.crate_name, "acacia-post");

    let src = binding_at(depth_copy, 0, 0);
    assert_eq!(
        src.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Depth,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        "the source is a `texture_depth_2d`, bound with a depth sample type"
    );

    let dst = binding_at(depth_copy, 0, 1);
    assert_eq!(dst.visibility, vec![EntryPointStage::Compute]);
    match &dst.ty {
        BindingType::StorageTexture {
            format,
            access,
            view_dimension,
        } => {
            assert_eq!(format, "r32float");
            assert_eq!(*access, acacia_shader_aot::StorageTextureAccess::WriteOnly);
            assert_eq!(*view_dimension, TextureViewDimension::D2);
        }
        other => panic!("expected storage texture, got {other:?}"),
    }

    let compute = depth_copy
        .entry_points
        .iter()
        .find(|ep| ep.stage == EntryPointStage::Compute)
        .expect("depth_copy compute entry point");
    assert_eq!(compute.workgroup_size, Some([8, 8, 1]));
}
