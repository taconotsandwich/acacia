use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde_json::Value;

use super::{MANIFEST_FILE, MANIFEST_SCHEMA, sha256};
use crate::author::GeneratedAuthorMedia;
use crate::generate::GeneratedFixtures;

#[derive(Default)]
pub(super) struct PreservedEntries {
    pub(super) fixtures: Vec<Value>,
    pub(super) author_media: Vec<Value>,
}

impl PreservedEntries {
    pub(super) fn load(
        output: &Path,
        generated: &GeneratedFixtures,
        author_media: &GeneratedAuthorMedia,
    ) -> Result<Self, String> {
        if generated.absent.is_empty() && author_media.absent.is_empty() {
            return Ok(Self::default());
        }
        let path = output.join(MANIFEST_FILE);
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => {
                return Err(format!(
                    "read existing fixture manifest {}: {error}",
                    path.display()
                ));
            }
        };
        let manifest: Value = serde_json::from_str(&source).map_err(|error| {
            format!(
                "parse existing fixture manifest {}: {error}",
                path.display()
            )
        })?;
        check_schema(&manifest)?;
        Ok(Self {
            fixtures: preserve_absent_entries(
                output,
                &manifest,
                "fixtures",
                generated.absent.iter().map(|fixture| fixture.spec.file),
            )?,
            author_media: preserve_absent_entries(
                output,
                &manifest,
                "author_media",
                author_media.absent.iter().map(|fixture| fixture.spec.file),
            )?,
        })
    }
}

pub(super) fn write_entry(json: &mut String, entry: &Value, comma: bool) -> Result<(), String> {
    let rendered = serde_json::to_string_pretty(entry)
        .map_err(|error| format!("render preserved fixture manifest entry: {error}"))?;
    let lines = rendered.lines().collect::<Vec<_>>();
    for (index, line) in lines.iter().enumerate() {
        writeln!(
            json,
            "    {line}{}",
            if comma && index + 1 == lines.len() {
                ","
            } else {
                ""
            }
        )
        .expect("write to String");
    }
    Ok(())
}

fn check_schema(manifest: &Value) -> Result<(), String> {
    match manifest.get("schema") {
        None => Err("fixture manifest: version is missing".to_owned()),
        Some(found) if found.as_u64() == Some(MANIFEST_SCHEMA) => Ok(()),
        Some(found) => Err(format!(
            "fixture manifest: unsupported version {found}; expected {MANIFEST_SCHEMA}"
        )),
    }
}

fn preserve_absent_entries<'a>(
    output: &Path,
    manifest: &Value,
    section: &str,
    files: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<Value>, String> {
    let entries = manifest[section]
        .as_array()
        .ok_or_else(|| format!("existing fixture manifest {section} is not an array"))?;
    let mut preserved = Vec::new();
    for file in files {
        let Some(entry) = entries
            .iter()
            .find(|entry| entry["file"].as_str() == Some(file))
        else {
            continue;
        };
        let expected_hash = entry["sha256"]
            .as_str()
            .ok_or_else(|| format!("existing manifest entry {file} has no SHA-256"))?;
        let actual_hash = sha256(&output.join(file))?;
        if actual_hash != expected_hash {
            return Err(format!(
                "declined fixture {file} does not match its existing manifest SHA-256"
            ));
        }
        preserved.push(entry.clone());
    }
    Ok(preserved)
}

#[cfg(test)]
#[path = "../tests/manifest/preserve/mod.rs"]
mod tests;
