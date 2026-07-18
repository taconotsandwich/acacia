//! Keystone emission tests: every composed variant of the real engine
//! corpus compiles to MSL and SPIR-V, and the artifact tree writer
//! round-trips byte-for-byte.

use std::collections::BTreeSet;
use std::path::Path;

use acacia_shader_aot::{
    emit_corpus, validate_engine_corpus, write_artifact_tree, EmitTarget, EntryPointStage,
};

/// Full-corpus emission succeeds for every variant on both targets, and the
/// artifact contents are structurally sound.
#[test]
fn engine_corpus_emits_on_both_targets() {
    let corpus = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));
    let report = emit_corpus(EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(corpus.total_variants, 85, "engine corpus size");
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
    assert!(artifact
        .entry_points
        .iter()
        .any(|ep| ep.stage == EntryPointStage::Vertex));

    let source = std::str::from_utf8(&artifact.bytes).expect("MSL must be UTF-8");
    for ep in &artifact.entry_points {
        assert!(
            source.contains(&ep.emitted_name),
            "MSL missing '{}'",
            ep.emitted_name
        );
    }
}

/// Artifact tree writer round-trip: content-key-addressed paths, one file
/// per artifact, bytes identical on read-back.
#[test]
fn artifact_tree_round_trips() {
    let report = emit_corpus(EmitTarget::ALL).unwrap_or_else(|e| panic!("{e}"));

    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("emission-tree");
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }

    let written = write_artifact_tree(&report, &root).unwrap();
    assert_eq!(written.len(), report.artifacts.len());

    for (path, artifact) in written.iter().zip(&report.artifacts) {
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

    std::fs::remove_dir_all(&root).unwrap();
}
