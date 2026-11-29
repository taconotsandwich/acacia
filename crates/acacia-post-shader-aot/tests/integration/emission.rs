use std::collections::BTreeSet;

use acacia_shader_aot::{
    BindingType, EmitTarget, EntryPointStage, TextureSampleType, TextureViewDimension,
    emit_registries,
};
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::{binding_at, find_reflection};

const REGISTRIES: &[CrateRegistry] = &[("acacia-post", acacia_post::shader_registry::VARIANT_SETS)];

#[test]
fn color_grading_msl_contains_its_entry_points() {
    let report = emit_registries(REGISTRIES, &[EmitTarget::Msl]).unwrap();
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

#[test]
fn depth_copy_reflection_carries_storage_texture_format() {
    let report = emit_registries(REGISTRIES, &[EmitTarget::SpirV]).unwrap();

    let depth_copy = find_reflection!(&report, "depth_copy", &[]);
    assert_eq!(depth_copy.crate_name, "acacia-post");

    let src = binding_at!(depth_copy, 0, 0);
    assert_eq!(
        src.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Depth,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        "the source is a `texture_depth_2d`, bound with a depth sample type"
    );

    let dst = binding_at!(depth_copy, 0, 1);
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
