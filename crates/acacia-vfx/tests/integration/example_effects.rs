//! The example effects in `tests/fixtures/effects` are part of the frozen
//! content surface: each must decode as a current document and validate
//! cleanly on the targets its `# targets:` line names, and fail on the ones
//! its `# rejects:` line names.

use std::path::Path;

use acacia_vfx::{
    decode_effect, validate_effect_for, ParticleBackend, ParticleDimension, ValidationTarget,
    CURRENT_SCHEMA,
};

fn target(name: &str) -> ValidationTarget {
    let (backend, dimension) = name
        .split_once('-')
        .unwrap_or_else(|| panic!("target `{name}` is not backend-dimension"));
    let backend = match backend {
        "cpu" => ParticleBackend::Cpu,
        "gpu" => ParticleBackend::Gpu,
        other => panic!("unknown backend `{other}`"),
    };
    let dimension = match dimension {
        "2d" => ParticleDimension::D2,
        "3d" => ParticleDimension::D3,
        other => panic!("unknown dimension `{other}`"),
    };
    ValidationTarget::new(backend, dimension)
}

/// The targets a `# key: a b c` comment line names.
fn targets(text: &str, key: &str) -> Vec<ValidationTarget> {
    let prefix = format!("# {key}:");
    text.lines()
        .filter_map(|line| line.strip_prefix(prefix.as_str()))
        .flat_map(str::split_whitespace)
        .map(target)
        .collect()
}

#[test]
fn every_example_effect_decodes_and_validates_on_its_targets() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/effects");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("the example effects directory")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "acaciadata"))
        .collect();
    paths.sort();
    assert!(paths.len() >= 6, "the example effects went missing");

    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let value = toml::from_str::<acacia_binary::Value>(&text)
            .unwrap_or_else(|error| panic!("{name} is not TOML: {error}"));
        let decoded = decode_effect(value).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            decoded.source_schema, CURRENT_SCHEMA,
            "{name} is not a current document"
        );
        assert!(
            decoded.warnings.is_empty(),
            "{name}: {:?}",
            decoded.warnings
        );

        let clean = targets(&text, "targets");
        assert!(!clean.is_empty(), "{name} names no target");
        for target in clean {
            let report = validate_effect_for(&decoded.effect, target);
            assert!(
                report.is_clean(),
                "{name} on {target:?}: {:?}",
                report.diagnostics()
            );
        }
        for target in targets(&text, "rejects") {
            let report = validate_effect_for(&decoded.effect, target);
            assert!(
                report.has_errors(),
                "{name} should not validate on {target:?}"
            );
        }
    }
}
