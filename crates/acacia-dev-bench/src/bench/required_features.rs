use std::{collections::BTreeSet, path::Path};

use toml::{Table, Value};

/// Fails unless the target's features, with the package's default features,
/// enable every feature its `[[bench]]` entry requires. Cargo otherwise skips
/// such a bench under `cargo bench --bench`, and the run fails only when it
/// starts.
pub(super) fn validate_required_features(
    target: &str,
    manifest_path: &Path,
    manifest: &str,
    bench: &str,
    features: &[String],
) -> Result<(), String> {
    let manifest: Table = toml::from_str(manifest)
        .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
    let entry = manifest
        .get("bench")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_table)
        .find(|entry| entry.get("name").and_then(Value::as_str) == Some(bench))
        .ok_or_else(|| {
            format!(
                "benchmark target '{target}' names bench '{bench}', which {} does not declare",
                manifest_path.display()
            )
        })?;
    let declared = manifest.get("features").and_then(Value::as_table);
    let enabled = enabled_features(declared, features);
    let missing: Vec<&str> = strings(entry.get("required-features"))
        .filter(|feature| !enabled.contains(feature))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "benchmark target '{target}' does not enable the features bench '{bench}' requires in {}: missing {}",
        manifest_path.display(),
        missing.join(", ")
    ))
}

// The package features that `default` plus `requested` turn on. Only plain
// feature names propagate; `dep:x` and `x/feature` items enable dependencies.
fn enabled_features<'a>(declared: Option<&'a Table>, requested: &'a [String]) -> BTreeSet<&'a str> {
    let mut enabled = BTreeSet::new();
    let mut pending: Vec<&str> = requested.iter().map(String::as_str).collect();
    pending.push("default");
    while let Some(feature) = pending.pop() {
        if !enabled.insert(feature) {
            continue;
        }
        let implied = declared.and_then(|declared| declared.get(feature));
        pending.extend(strings(implied).filter(|item| !item.contains([':', '/'])));
    }
    enabled
}

fn strings(value: Option<&Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

#[cfg(test)]
#[path = "../tests/bench/required_features/mod.rs"]
mod tests;
