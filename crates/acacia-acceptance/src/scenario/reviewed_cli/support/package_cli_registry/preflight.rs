use std::{fmt, path::Path};

use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::bounded_file::read_bounded_nofollow_regular_file;

#[derive(Clone, Copy)]
struct RegistryPreflightLimits {
    max_config_bytes: usize,
    max_index_bytes: usize,
    max_line_bytes: usize,
    max_index_files: usize,
    max_entries_per_index: usize,
    max_total_entries: usize,
    max_dependencies_per_entry: usize,
    max_total_dependencies: usize,
}

// File and line bounds leave ample room for temporary repository paths. Shape
// bounds deliberately match the five-package reviewed fixture (seven releases,
// at most three releases per package, and four dependency edges) so expanding
// that security-sensitive input requires an explicit review.
const PRODUCTION_LIMITS: RegistryPreflightLimits = RegistryPreflightLimits {
    max_config_bytes: 4 * 1024,
    max_index_bytes: 16 * 1024,
    max_line_bytes: 4 * 1024,
    max_index_files: 5,
    max_entries_per_index: 3,
    max_total_entries: 7,
    max_dependencies_per_entry: 1,
    max_total_dependencies: 4,
};

pub(in crate::scenario) fn preflight_production_registry(
    root: &Path,
    package_names: &[&str],
) -> Result<(), String> {
    if package_names.len() > PRODUCTION_LIMITS.max_index_files {
        return Err(format!(
            "production registry has {} reviewed index files, exceeding the {}-file limit",
            package_names.len(),
            PRODUCTION_LIMITS.max_index_files
        ));
    }

    let config_path = root.join("config.toml");
    let config = read_registry_file(
        &config_path,
        "production registry config",
        PRODUCTION_LIMITS.max_config_bytes,
    )?;

    let mut indexes = Vec::new();
    indexes
        .try_reserve_exact(package_names.len())
        .map_err(|error| format!("reserve production registry index snapshots: {error}"))?;
    for name in package_names {
        let prefix = name.get(..2).unwrap_or(name);
        let path = root.join("index").join(prefix).join(name);
        let bytes = read_registry_file(
            &path,
            &format!("production registry index `{name}`"),
            PRODUCTION_LIMITS.max_index_bytes,
        )?;
        indexes.push((*name, bytes));
    }

    let borrowed = indexes
        .iter()
        .map(|(name, bytes)| (*name, bytes.as_slice()))
        .collect::<Vec<_>>();
    preflight_registry_snapshot(&config, &borrowed, PRODUCTION_LIMITS)
}

fn read_registry_file(path: &Path, label: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let max_bytes = u64::try_from(max_bytes)
        .map_err(|_| format!("{label} byte limit does not fit this host"))?;
    read_bounded_nofollow_regular_file(path, label, max_bytes, None)
        .map_err(|error| format!("read {label}: {error}"))
}

fn preflight_registry_snapshot(
    config: &[u8],
    indexes: &[(&str, &[u8])],
    limits: RegistryPreflightLimits,
) -> Result<(), String> {
    validate_file_bytes(
        config,
        "production registry config",
        limits.max_config_bytes,
    )?;
    visit_lines(
        config,
        "production registry config",
        limits.max_line_bytes,
        |_, _| Ok(()),
    )?;
    if indexes.len() > limits.max_index_files {
        return Err(format!(
            "production registry has {} index files, exceeding the {}-file limit",
            indexes.len(),
            limits.max_index_files
        ));
    }

    // Count every entry in every bounded line before invoking even the bounded
    // JSON dependency scanner. Product deserialization and lookup happen only
    // after this entire preflight succeeds.
    let mut total_entries = 0usize;
    for (name, bytes) in indexes {
        let label = format!("production registry index `{name}`");
        validate_file_bytes(bytes, &label, limits.max_index_bytes)?;
        let entries = count_index_entries(bytes, &label, limits)?;
        total_entries = total_entries
            .checked_add(entries)
            .ok_or_else(|| "production registry entry count overflowed".to_owned())?;
        if total_entries > limits.max_total_entries {
            return Err(format!(
                "production registry has {total_entries} entries, exceeding the {}-entry limit",
                limits.max_total_entries
            ));
        }
    }

    let mut total_dependencies = 0usize;
    for (name, bytes) in indexes {
        let label = format!("production registry index `{name}`");
        visit_lines(bytes, &label, limits.max_line_bytes, |line_number, line| {
            if line.trim().is_empty() {
                return Ok(());
            }
            let dependencies =
                count_entry_dependencies(line.trim().as_bytes(), limits.max_dependencies_per_entry)
                    .map_err(|error| {
                        format!("{label} line {line_number} failed bounded JSON preflight: {error}")
                    })?;
            total_dependencies = total_dependencies
                .checked_add(dependencies)
                .ok_or_else(|| "production registry dependency count overflowed".to_owned())?;
            if total_dependencies > limits.max_total_dependencies {
                return Err(format!(
                        "production registry has {total_dependencies} dependencies, exceeding the {}-dependency limit",
                        limits.max_total_dependencies
                    ));
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn validate_file_bytes(bytes: &[u8], label: &str, max_bytes: usize) -> Result<(), String> {
    if bytes.len() > max_bytes {
        return Err(format!(
            "{label} is {} bytes, exceeding the {max_bytes}-byte limit",
            bytes.len()
        ));
    }
    Ok(())
}

fn count_index_entries(
    bytes: &[u8],
    label: &str,
    limits: RegistryPreflightLimits,
) -> Result<usize, String> {
    let mut entries = 0usize;
    visit_lines(bytes, label, limits.max_line_bytes, |_, line| {
        if line.trim().is_empty() {
            return Ok(());
        }
        entries = entries
            .checked_add(1)
            .ok_or_else(|| format!("{label} entry count overflowed"))?;
        if entries > limits.max_entries_per_index {
            return Err(format!(
                "{label} has {entries} entries, exceeding the {}-entry per-index limit",
                limits.max_entries_per_index
            ));
        }
        Ok(())
    })?;
    Ok(entries)
}

fn visit_lines(
    bytes: &[u8],
    label: &str,
    max_line_bytes: usize,
    mut visit: impl FnMut(usize, &str) -> Result<(), String>,
) -> Result<(), String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| format!("{label} is not valid UTF-8: {error}"))?;
    for (line_index, line) in text.lines().enumerate() {
        let line_number = line_index
            .checked_add(1)
            .ok_or_else(|| format!("{label} line count overflowed"))?;
        if line.len() > max_line_bytes {
            return Err(format!(
                "{label} line {line_number} is {} bytes, exceeding the {max_line_bytes}-byte line limit",
                line.len()
            ));
        }
        visit(line_number, line)?;
    }
    Ok(())
}

fn count_entry_dependencies(bytes: &[u8], max_dependencies: usize) -> Result<usize, String> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let count = EntryDependencySeed { max_dependencies }
        .deserialize(&mut deserializer)
        .map_err(|error| error.to_string())?;
    deserializer.end().map_err(|error| error.to_string())?;
    Ok(count)
}

struct EntryDependencySeed {
    max_dependencies: usize,
}

impl<'de> DeserializeSeed<'de> for EntryDependencySeed {
    type Value = usize;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_map(EntryDependencyVisitor {
            max_dependencies: self.max_dependencies,
        })
    }
}

struct EntryDependencyVisitor {
    max_dependencies: usize,
}

impl<'de> Visitor<'de> for EntryDependencyVisitor {
    type Value = usize;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a registry entry object")
    }

    fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
    where
        M: MapAccess<'de>,
    {
        let mut dependencies = None;
        while let Some(field) = map.next_key::<RegistryEntryField>()? {
            match field {
                RegistryEntryField::Dependencies => {
                    if dependencies.is_some() {
                        return Err(de::Error::duplicate_field("deps"));
                    }
                    dependencies = Some(map.next_value_seed(DependencyCountSeed {
                        max_dependencies: self.max_dependencies,
                    })?);
                }
                RegistryEntryField::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(dependencies.unwrap_or(0))
    }
}

#[derive(serde::Deserialize)]
#[serde(field_identifier)]
enum RegistryEntryField {
    #[serde(rename = "deps")]
    Dependencies,
    #[serde(other)]
    Other,
}

struct DependencyCountSeed {
    max_dependencies: usize,
}

impl<'de> DeserializeSeed<'de> for DependencyCountSeed {
    type Value = usize;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_seq(DependencyCountVisitor {
            max_dependencies: self.max_dependencies,
        })
    }
}

struct DependencyCountVisitor {
    max_dependencies: usize,
}

impl<'de> Visitor<'de> for DependencyCountVisitor {
    type Value = usize;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a dependency array")
    }

    fn visit_seq<S>(self, mut sequence: S) -> Result<Self::Value, S::Error>
    where
        S: SeqAccess<'de>,
    {
        let mut dependencies = 0usize;
        while sequence.next_element::<IgnoredAny>()?.is_some() {
            dependencies = dependencies
                .checked_add(1)
                .ok_or_else(|| de::Error::custom("registry dependency count overflowed"))?;
            if dependencies > self.max_dependencies {
                return Err(de::Error::custom(format_args!(
                    "entry has {dependencies} dependencies, exceeding the {}-dependency per-entry limit",
                    self.max_dependencies
                )));
            }
        }
        Ok(dependencies)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn broad_limits() -> RegistryPreflightLimits {
        RegistryPreflightLimits {
            max_config_bytes: 1_024,
            max_index_bytes: 1_024,
            max_line_bytes: 1_024,
            max_index_files: 8,
            max_entries_per_index: 8,
            max_total_entries: 16,
            max_dependencies_per_entry: 8,
            max_total_dependencies: 16,
        }
    }

    fn entry(dependencies: usize) -> String {
        let dependencies = (0..dependencies)
            .map(|index| format!("\"dep-{index}\""))
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"deps\":[{dependencies}]}}")
    }

    fn joined(entries: &[String]) -> String {
        entries.join("\n")
    }

    #[test]
    fn production_shape_limits_accept_the_reviewed_fixture_shape() {
        let alpha = entry(1);
        let beta = entry(1);
        let shared = joined(&[entry(0), entry(0), entry(0)]);
        let cycle_a = entry(1);
        let cycle_b = entry(1);
        let indexes = [
            ("c11-alpha", alpha.as_bytes()),
            ("c11-beta", beta.as_bytes()),
            ("c11-shared", shared.as_bytes()),
            ("c11-cycle-a", cycle_a.as_bytes()),
            ("c11-cycle-b", cycle_b.as_bytes()),
        ];

        preflight_registry_snapshot(b"[registry]\n", &indexes, PRODUCTION_LIMITS).unwrap();
    }

    #[test]
    fn config_bytes_accept_the_limit_and_reject_the_next_byte() {
        let mut limits = broad_limits();
        limits.max_config_bytes = 4;

        preflight_registry_snapshot(b"abcd", &[], limits).unwrap();
        let error = preflight_registry_snapshot(b"abcde", &[], limits).unwrap_err();
        assert!(error.contains("5 bytes"));
    }

    #[test]
    fn index_bytes_accept_the_limit_and_reject_the_next_byte() {
        let mut limits = broad_limits();
        let line = entry(0);
        limits.max_index_bytes = line.len();
        let exact = [("pkg", line.as_bytes())];
        preflight_registry_snapshot(b"", &exact, limits).unwrap();

        let over = format!("{line}\n");
        let error =
            preflight_registry_snapshot(b"", &[("pkg", over.as_bytes())], limits).unwrap_err();
        assert!(error.contains("exceeding the"));
    }

    #[test]
    fn line_bytes_accept_the_limit_and_reject_the_next_byte() {
        let mut limits = broad_limits();
        let line = entry(0);
        limits.max_line_bytes = line.len();
        preflight_registry_snapshot(b"", &[("pkg", line.as_bytes())], limits).unwrap();

        let over = format!("{line} ");
        let error =
            preflight_registry_snapshot(b"", &[("pkg", over.as_bytes())], limits).unwrap_err();
        assert!(error.contains("byte line limit"));
    }

    #[test]
    fn index_file_count_accepts_the_limit_and_rejects_the_next_file() {
        let mut limits = broad_limits();
        limits.max_index_files = 2;
        let exact = [("a", b"".as_slice()), ("b", b"".as_slice())];
        preflight_registry_snapshot(b"", &exact, limits).unwrap();

        let over = [
            ("a", b"".as_slice()),
            ("b", b"".as_slice()),
            ("c", b"".as_slice()),
        ];
        let error = preflight_registry_snapshot(b"", &over, limits).unwrap_err();
        assert!(error.contains("3 index files"));
    }

    #[test]
    fn entry_counts_accept_per_index_and_total_limits_then_reject_next() {
        let mut limits = broad_limits();
        limits.max_entries_per_index = 2;
        limits.max_total_entries = 3;
        let one = entry(0);
        let two = joined(&[entry(0), entry(0)]);
        let exact = [("a", two.as_bytes()), ("b", one.as_bytes())];
        preflight_registry_snapshot(b"", &exact, limits).unwrap();

        let per_index_over = joined(&[entry(0), entry(0), entry(0)]);
        let error = preflight_registry_snapshot(b"", &[("a", per_index_over.as_bytes())], limits)
            .unwrap_err();
        assert!(error.contains("per-index limit"));

        let total_over = [("a", two.as_bytes()), ("b", two.as_bytes())];
        let error = preflight_registry_snapshot(b"", &total_over, limits).unwrap_err();
        assert!(error.contains("4 entries"));
    }

    #[test]
    fn dependency_counts_accept_per_entry_and_total_limits_then_reject_next() {
        let mut limits = broad_limits();
        limits.max_dependencies_per_entry = 2;
        limits.max_total_dependencies = 3;
        let two = entry(2);
        let one = entry(1);
        let exact = [("a", two.as_bytes()), ("b", one.as_bytes())];
        preflight_registry_snapshot(b"", &exact, limits).unwrap();

        let per_entry_over = entry(3);
        let error = preflight_registry_snapshot(b"", &[("a", per_entry_over.as_bytes())], limits)
            .unwrap_err();
        assert!(error.contains("per-entry limit"));

        let total_over = [("a", two.as_bytes()), ("b", two.as_bytes())];
        let error = preflight_registry_snapshot(b"", &total_over, limits).unwrap_err();
        assert!(error.contains("4 dependencies"));
    }

    #[test]
    fn all_entry_counts_are_bounded_before_json_preflight() {
        let mut limits = broad_limits();
        limits.max_total_entries = 1;
        let error = preflight_registry_snapshot(b"", &[("a", b"not-json\nstill-not-json")], limits)
            .unwrap_err();

        assert!(error.contains("2 entries"));
        assert!(!error.contains("JSON"));
    }
}
