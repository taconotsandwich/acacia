use std::collections::BTreeSet;

use super::{IMPORT_WORKER_NAME, ScriptImageMode, render};
use crate::native_plugins::EngineSource;

/// The Cargo package of each `acacia_*` path root that `source` names.
fn crates_named_in(source: &str) -> BTreeSet<String> {
    source
        .match_indices("::")
        .filter_map(|(end, _)| {
            let root = source[..end]
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()?;
            root.starts_with("acacia_").then(|| root.replace('_', "-"))
        })
        .collect()
}

fn import_worker(bins: &toml::Value) -> &toml::Value {
    bins.as_array()
        .unwrap()
        .iter()
        .find(|bin| bin["name"].as_str() == Some(IMPORT_WORKER_NAME))
        .expect("the import worker is a declared bin")
}

#[test]
fn a_test_play_image_declares_every_crate_its_import_worker_names() {
    let root = EngineSource::editor_root().unwrap();
    let (manifest, _) = render(
        &root,
        &root,
        &[],
        false,
        ScriptImageMode::Play,
        true,
        &Default::default(),
    )
    .unwrap();
    let manifest: toml::Table = toml::from_str(&manifest).unwrap();
    let source = std::fs::read_to_string(import_worker(&manifest["bin"])["path"].as_str().unwrap()).unwrap();
    let named = crates_named_in(&source);
    assert!(named.contains("acacia-process-supervisor"), "{named:?}");

    // The worker's own package says what it needs: the bin's required
    // features, and what those features turn on in each crate it names.
    let import: toml::Table =
        toml::from_str(&std::fs::read_to_string(root.join("crates/acacia-import/Cargo.toml")).unwrap()).unwrap();
    let required = import_worker(&import["bin"])["required-features"].as_array().unwrap();
    for name in named {
        let declared = manifest["dependencies"]
            .get(&name)
            .unwrap_or_else(|| panic!("the import worker names {name}, which the image does not declare"));
        let declared = declared
            .get("features")
            .and_then(toml::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let needed: Vec<toml::Value> = if name == "acacia-import" {
            required.clone()
        } else {
            let prefix = format!("{name}/");
            required
                .iter()
                .flat_map(|feature| import["features"][feature.as_str().unwrap()].as_array().unwrap())
                .filter_map(|entry| entry.as_str()?.strip_prefix(&prefix).map(Into::into))
                .collect()
        };
        for feature in needed {
            assert!(
                declared.contains(&feature),
                "{name} must enable {feature} for the import worker"
            );
        }
    }
}
