use std::fmt::Debug;

use acacia_rhi::BackendId;
use acacia_shader::ShaderLibrary;
use serde::{Serialize, de::DeserializeOwned};

pub fn assert_wgpu_library(library: &ShaderLibrary, variants: usize) {
    assert_eq!(library.len(), variants);
    assert!(
        library
            .iter()
            .all(|(_, package)| package.artifact(BackendId::WGPU).is_some())
    );
}

pub fn assert_ash_library(library: &ShaderLibrary, variants: usize) {
    assert_eq!(library.len(), variants);
    for (_, package) in library.iter() {
        let artifact = package.artifact(BackendId::VULKAN).unwrap();
        let abi = acacia_rhi_ash::decode_ash_backend_abi(&artifact.artifact.backend_abi).unwrap();
        assert_eq!(abi.reflection.entries.len(), package.entries().len());
    }
}

pub fn artifact_directory() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

pub fn assert_json_round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(
    value: &T,
    context: &str,
) {
    let json = serde_json::to_string_pretty(value).unwrap();
    let parsed: T = serde_json::from_str(&json).unwrap();
    assert_eq!(&parsed, value, "{context}");
}

pub fn assert_json_bytes_equal<T: DeserializeOwned + PartialEq + Debug>(
    bytes: &[u8],
    expected: &T,
    context: &str,
) {
    let parsed: T = serde_json::from_slice(bytes).unwrap();
    assert_eq!(&parsed, expected, "{context}");
}

#[macro_export]
macro_rules! assert_registries_bake {
    ($aot:path, $registries:expr) => {{
        use shader_aot::{ShaderBackend, build_shader_library, validate_registries};
        use $aot as shader_aot;
        let registries = $registries;
        assert!(!registries.is_empty(), "a package must register shaders");
        let report = validate_registries(registries).unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(report.crates.len(), registries.len());
        for (crate_report, (crate_name, sets)) in report.crates.iter().zip(registries) {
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

        let wgpu = build_shader_library(registries, &[ShaderBackend::Wgpu]).unwrap();
        $crate::corpus::assert_wgpu_library(&wgpu, report.total_variants);
        let ash = build_shader_library(registries, &[ShaderBackend::Ash]).unwrap();
        $crate::corpus::assert_ash_library(&ash, report.total_variants);
    }};
}

#[macro_export]
macro_rules! assert_registries_emit {
    ($aot:path, $registries:expr) => {{
        use shader_aot::{EmitTarget, emit_registries, validate_registries, write_artifact_tree};
        use std::collections::BTreeSet;
        use $aot as shader_aot;
        let registries = $registries;
        let corpus = validate_registries(registries).unwrap_or_else(|e| panic!("{e}"));
        let report = emit_registries(registries, EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));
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
            $crate::corpus::assert_json_round_trip(
                reflection,
                &format!(
                    "{}.{:016x}: JSON round-trip",
                    reflection.set_name, reflection.content_key
                ),
            );
        }

        let root = $crate::corpus::artifact_directory();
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
            $crate::corpus::assert_json_bytes_equal(
                &bytes,
                reflection,
                &format!("{name}: reflection round-trip"),
            );
        }
    }};
}
