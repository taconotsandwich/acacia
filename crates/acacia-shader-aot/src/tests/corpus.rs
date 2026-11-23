//! Each engine package's shaders bake on their own, behind that package's
//! feature, so a broken package fails only its own tests.

use std::collections::BTreeSet;

use acacia_rhi::BackendId;

use crate::{
    CrateRegistry, ENGINE_SHADER_REGISTRIES, EmitTarget, ShaderBackend, VariantReflection,
    build_shader_library, emit_registries, validate_registries, write_artifact_tree,
};

/// The named engine registries, in registry order.
pub(super) fn package_registries(names: &[&str]) -> Vec<CrateRegistry> {
    let registries: Vec<CrateRegistry> = ENGINE_SHADER_REGISTRIES
        .iter()
        .filter(|(name, _)| names.contains(name))
        .copied()
        .collect();
    assert_eq!(
        registries.len(),
        names.len(),
        "every named registry is registered: {names:?}"
    );
    registries
}

/// The package's registries compose and fully naga-validate with consistent
/// bookkeeping and unique variant keys, and its wgpu and ash libraries carry
/// every validated variant.
fn assert_package_bakes(names: &[&str]) {
    let registries = package_registries(names);
    let report = validate_registries(&registries).unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(report.crates.len(), registries.len());
    for (crate_report, (crate_name, sets)) in report.crates.iter().zip(&registries) {
        assert_eq!(crate_report.crate_name, *crate_name);
        assert_eq!(crate_report.set_count, sets.len());
        let expected_variants: usize = sets.iter().map(|s| s.define_sets.len()).sum();
        assert_eq!(
            crate_report.variant_count, expected_variants,
            "{crate_name}: one composed variant per registered define set"
        );
        assert_eq!(crate_report.variants.len(), crate_report.variant_count);
        assert!(
            crate_report.set_count > 0,
            "{crate_name}: a registered crate must declare at least one set"
        );
    }
    assert_eq!(
        report.total_sets,
        report.crates.iter().map(|c| c.set_count).sum::<usize>()
    );
    assert_eq!(
        report.total_variants,
        report.crates.iter().map(|c| c.variant_count).sum::<usize>()
    );

    // Variant identity within one set is unique: no two composed variants of
    // the same set share a content key (defines are part of the key).
    for crate_report in &report.crates {
        let mut keys: Vec<(&str, u64)> = crate_report
            .variants
            .iter()
            .map(|v| (v.set_name.as_str(), v.content_key))
            .collect();
        let before = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(
            keys.len(),
            before,
            "{}: duplicate (set, content_key) pair",
            crate_report.crate_name
        );
    }

    let wgpu = build_shader_library(&registries, &[ShaderBackend::Wgpu]).unwrap();
    assert_eq!(wgpu.len(), report.total_variants);
    assert!(
        wgpu.iter()
            .all(|(_, package)| package.artifact(BackendId::WGPU).is_some())
    );

    let ash = build_shader_library(&registries, &[ShaderBackend::Ash]).unwrap();
    assert_eq!(ash.len(), report.total_variants);
    for (_, package) in ash.iter() {
        let artifact = package.artifact(BackendId::VULKAN).unwrap();
        let abi = acacia_rhi_ash::decode_ash_backend_abi(&artifact.artifact.backend_abi).unwrap();
        assert_eq!(abi.reflection.entries.len(), package.entries().len());
    }
}

/// Every variant of the package emits structurally sound MSL and SPIR-V with
/// one reflection record each; reflections survive a JSON round-trip and the
/// artifact tree writer round-trips byte-for-byte.
fn assert_package_emits(names: &[&str]) {
    let registries = package_registries(names);
    let corpus = validate_registries(&registries).unwrap_or_else(|e| panic!("{e}"));
    let report = emit_registries(&registries, EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));
    let registered_variants = registries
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
        let json = serde_json::to_string_pretty(reflection).unwrap();
        let parsed: VariantReflection = serde_json::from_str(&json).unwrap();
        assert_eq!(
            &parsed, reflection,
            "{}.{:016x}: JSON round-trip",
            reflection.set_name, reflection.content_key
        );
    }

    let root = tempfile::tempdir().unwrap();
    let written = write_artifact_tree(&report, root.path()).unwrap();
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
}

/// One test module per package, compiled only with that package's feature.
macro_rules! package_corpus {
    ($($package:ident: $gate:meta => [$($registry:literal),+];)+) => {$(
        #[$gate]
        mod $package {
            const REGISTRIES: &[&str] = &[$($registry),+];

            #[test]
            fn validates_and_bakes_for_wgpu_and_ash() {
                super::assert_package_bakes(REGISTRIES);
            }

            #[test]
            fn emits_msl_and_spirv_with_reflection() {
                super::assert_package_emits(REGISTRIES);
            }

            #[cfg(feature = "acacia-rendering3d")]
            #[test]
            fn light_records_match_the_uploaded_layout() {
                crate::tests::light_layout::light_declaring_sets(REGISTRIES);
            }
        }
    )+};
}

package_corpus! {
    rendering: cfg(feature = "acacia-rendering") => ["acacia-render"];
    rendering2d: cfg(feature = "acacia-rendering2d") => ["acacia-render2d"];
    lighting2d: cfg(feature = "acacia-lighting2d") => ["acacia-lighting2d"];
    tilemap: cfg(any(feature = "acacia-tilemap", feature = "acacia-tilemap3d")) => ["acacia-tilemap"];
    post: cfg(feature = "acacia-post") => ["acacia-post"];
    rendering3d: cfg(feature = "acacia-rendering3d") => [
        "acacia-light3d",
        "acacia-line",
        "acacia-material",
        "acacia-render3d"
    ];
    terrain2d: cfg(feature = "acacia-terrain2d") => ["acacia-terrain2d"];
    terrain3d: cfg(feature = "acacia-terrain3d") => ["acacia-terrain3d"];
    ui: cfg(feature = "acacia-ui") => ["acacia-ui-paint"];
    particles: cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d")) => [
        "acacia-vfx"
    ];
    environment3d: cfg(feature = "acacia-environment3d") => ["acacia-environment"];
    water: cfg(feature = "acacia-water") => ["acacia-water"];
}
