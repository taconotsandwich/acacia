use super::EditorProjectError;
use acacia_project::classification::{FileChange, renamed_tag, tag_reference_changes};
use std::path::Path;

pub(super) fn prepare_tag_edit(
    project: &Path,
    index: usize,
    value: &str,
) -> Result<(Vec<FileChange>, Option<String>), EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidSettingsFieldValue {
        field: "tags".to_string(),
        message,
    };
    let path = project.join("settings/project/tags.acaciadata");
    let before = match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let source =
        std::str::from_utf8(before.as_deref().unwrap_or_default()).map_err(|error| invalid(error.to_string()))?;
    let mut document: toml_edit::DocumentMut = source
        .parse()
        .map_err(|error: toml_edit::TomlError| invalid(error.to_string()))?;
    let mut names = document
        .get("tags")
        .and_then(toml_edit::Item::as_array)
        .into_iter()
        .flatten()
        .map(|value| {
            value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| invalid("tag must be a string".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if index > names.len() {
        return Err(invalid("tag index is out of bounds".into()));
    }
    let old = names.get(index).cloned();
    let new = value.trim();
    let mut changes = Vec::new();
    if let Some(old) = &old {
        if old != new {
            changes = tag_reference_changes(project, old, (!new.is_empty()).then_some(new))
                .map_err(|error| invalid(error.to_string()))?;
            names = names
                .into_iter()
                .filter_map(|name| match renamed_tag(&name, old, new) {
                    Some(_) if new.is_empty() => None,
                    Some(name) => Some(name),
                    None => Some(name),
                })
                .collect();
        }
    } else if !new.is_empty() {
        names.push(new.to_string());
    }
    acacia_ecs::TagRegistry::new(&names).map_err(|error| invalid(error.to_string()))?;
    document["type"] = toml_edit::value("acacia.app.tagsettings");
    document["tags"] = toml_edit::value(names.into_iter().collect::<toml_edit::Array>());
    changes.insert(
        0,
        FileChange {
            path,
            before,
            after: Some(document.to_string().into_bytes()),
        },
    );
    Ok((changes, old))
}
