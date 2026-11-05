//! Keystone emission tests: every composed variant of the real engine
//! corpus compiles to MSL and SPIR-V with bind-layout reflection, and the
//! artifact tree writer round-trips byte-for-byte.

use std::collections::BTreeSet;
use std::path::Path;

use acacia_shader_aot::{
    BindingArraySize, BindingType, ENGINE_SHADER_REGISTRIES, EmissionReport, EmitTarget,
    EntryPointStage, ReflectedBinding, TextureSampleType, TextureViewDimension, VariantReflection,
    emit_corpus, validate_engine_corpus, write_artifact_tree,
};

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

/// Full-corpus emission succeeds for every variant on both targets, and the
/// artifact contents are structurally sound.
#[test]
fn engine_corpus_emits_on_both_targets() {
    let corpus = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));
    let report = emit_corpus(EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));
    let registered_variants = ENGINE_SHADER_REGISTRIES
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .map(|set| set.define_sets.len())
        .sum::<usize>();

    assert_eq!(corpus.total_variants, registered_variants);
    assert_eq!(report.corpus_variants, corpus.total_variants);
    assert_eq!(
        report.count_for(EmitTarget::Msl),
        corpus.total_variants,
        "every composed variant must emit MSL"
    );
    assert_eq!(
        report.count_for(EmitTarget::SpirV),
        corpus.total_variants,
        "every composed variant must emit SPIR-V"
    );
    assert_eq!(report.artifacts.len(), corpus.total_variants * 2);

    let mut total_entry_points = 0;
    for artifact in &report.artifacts {
        assert!(
            !artifact.bytes.is_empty(),
            "{} {}: empty artifact",
            artifact.set_name,
            artifact.target
        );
        total_entry_points += artifact.entry_points.len();
        match artifact.target {
            EmitTarget::Msl => {
                let source = std::str::from_utf8(&artifact.bytes)
                    .unwrap_or_else(|_| panic!("{}: MSL must be UTF-8", artifact.set_name));
                assert!(
                    source.contains("#include <metal_stdlib>"),
                    "{}: missing MSL preamble",
                    artifact.set_name
                );
                for ep in &artifact.entry_points {
                    assert!(
                        source.contains(&ep.emitted_name),
                        "{}: MSL missing entry point '{}'",
                        artifact.set_name,
                        ep.emitted_name
                    );
                }
            }
            EmitTarget::SpirV => {
                assert_eq!(
                    artifact.bytes.len() % 4,
                    0,
                    "{}: SPIR-V must be whole words",
                    artifact.set_name
                );
                let magic = u32::from_le_bytes(artifact.bytes[0..4].try_into().unwrap());
                assert_eq!(magic, 0x0723_0203, "{}: SPIR-V magic", artifact.set_name);
                let version = u32::from_le_bytes(artifact.bytes[4..8].try_into().unwrap());
                assert_eq!(version, 0x0001_0300, "{}: SPIR-V 1.3", artifact.set_name);
            }
        }
    }
    assert!(total_entry_points > 0, "corpus must expose entry points");

    assert_eq!(
        report.reflections.len(),
        corpus.total_variants,
        "one reflection record per composed variant"
    );
    let reflected: BTreeSet<(&str, u64)> = report
        .reflections
        .iter()
        .map(|r| (r.set_name.as_str(), r.content_key))
        .collect();
    assert_eq!(
        reflected.len(),
        report.reflections.len(),
        "reflection identity (set, content_key) must be unique"
    );
    for artifact in &report.artifacts {
        assert!(
            reflected.contains(&(artifact.set_name.as_str(), artifact.content_key)),
            "{}: artifact {:016x} has no reflection record",
            artifact.set_name,
            artifact.content_key
        );
    }
    for reflection in &report.reflections {
        assert!(
            !reflection.entry_points.is_empty(),
            "{}: reflection must list entry points",
            reflection.set_name
        );
    }
}

/// Named spot-check: the acacia-post `color_grading` set keeps its three
/// WGSL entry points in the emitted MSL.
#[test]
fn color_grading_msl_contains_its_entry_points() {
    let report = emit_corpus(&[EmitTarget::Msl]).unwrap_or_else(|e| panic!("{e}"));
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
    let report = emit_corpus(&[EmitTarget::SpirV]).unwrap_or_else(|e| panic!("{e}"));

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
    let report = emit_corpus(&[EmitTarget::SpirV]).unwrap_or_else(|e| panic!("{e}"));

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
    let report = emit_corpus(&[EmitTarget::SpirV]).unwrap_or_else(|e| panic!("{e}"));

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

/// Reflection records survive a JSON round-trip unchanged.
#[test]
fn reflection_json_round_trips() {
    let report = emit_corpus(&[EmitTarget::SpirV]).unwrap_or_else(|e| panic!("{e}"));
    for reflection in &report.reflections {
        let json = serde_json::to_string_pretty(reflection).unwrap();
        let parsed: VariantReflection = serde_json::from_str(&json).unwrap();
        assert_eq!(
            &parsed, reflection,
            "{}.{:016x}: JSON round-trip",
            reflection.set_name, reflection.content_key
        );
    }
}

/// Artifact tree writer round-trip: content-key-addressed paths, one file
/// per artifact plus one reflection file per variant, contents identical on
/// read-back.
#[test]
fn artifact_tree_round_trips() {
    let report = emit_corpus(EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));

    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("emission-tree");
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }

    let written = write_artifact_tree(&report, &root).unwrap();
    assert_eq!(
        written.len(),
        report.artifacts.len() + report.reflections.len(),
        "one file per artifact plus one reflection file per variant"
    );
    let (artifact_paths, reflection_paths) = written.split_at(report.artifacts.len());

    for (path, artifact) in artifact_paths.iter().zip(&report.artifacts) {
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name, artifact.file_name());
        assert!(
            name.contains(&format!("{:016x}", artifact.content_key)),
            "path '{name}' must embed the content key"
        );
        assert_eq!(
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            artifact.target.dir_name()
        );
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(bytes, artifact.bytes, "{name}: round-trip bytes");
    }

    for (path, reflection) in reflection_paths.iter().zip(&report.reflections) {
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name, reflection.file_name());
        assert_eq!(
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            "reflect"
        );
        let bytes = std::fs::read(path).unwrap();
        let parsed: VariantReflection = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(&parsed, reflection, "{name}: reflection round-trip");
    }

    std::fs::remove_dir_all(&root).unwrap();
}
