use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, TableLike, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
fn document(bytes: &[u8]) -> Result<DocumentMut, String> {
    std::str::from_utf8(bytes)
        .map_err(|error| error.to_string())?
        .parse()
        .map_err(|error: toml_edit::TomlError| error.to_string())
}
fn write(path: &Path, bytes: Option<&[u8]>) -> Result<(), String> {
    if let Some(bytes) = bytes {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        std::fs::write(&temp, bytes).map_err(|error| error.to_string())?;
        if let Err(error) = std::fs::rename(&temp, path) {
            let _ = std::fs::remove_file(temp);
            return Err(error.to_string());
        }
    } else if path.exists() {
        std::fs::remove_file(path).map_err(|error| error.to_string())?;
    }
    Ok(())
}

// Validate every input before writing; roll back completed writes on an I/O error.
pub fn apply_changes(changes: &[FileChange], reverse: bool) -> Result<(), String> {
    for change in changes {
        let expected = if reverse {
            &change.after
        } else {
            &change.before
        };
        if &read(&change.path)? != expected {
            return Err(format!(
                "{} changed since the edit was prepared",
                change.path.display()
            ));
        }
    }
    for (index, change) in changes.iter().enumerate() {
        let after = if reverse {
            &change.before
        } else {
            &change.after
        };
        if let Err(error) = write(&change.path, after.as_deref()) {
            let mut rollback_errors = Vec::new();
            for previous in changes[..index].iter().rev() {
                let before = if reverse {
                    &previous.after
                } else {
                    &previous.before
                };
                if let Err(error) = write(&previous.path, before.as_deref()) {
                    rollback_errors.push(error);
                }
            }
            return Err(format!("{error}; rollback errors: {rollback_errors:?}"));
        }
    }
    Ok(())
}

pub fn authored_files(project: &Path) -> Result<Vec<PathBuf>, String> {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            if kind.is_symlink() {
                return Err(format!(
                    "refusing to rewrite symlink {}",
                    entry.path().display()
                ));
            }
            if kind.is_dir() {
                walk(&entry.path(), files)?;
            } else if matches!(
                entry.path().extension().and_then(|ext| ext.to_str()),
                Some("acacia" | "acaciadata")
            ) {
                files.push(entry.path());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(&project.join("assets"), &mut files)?;
    files.sort();
    Ok(files)
}

fn visit(
    item: &mut Item,
    action: &mut impl FnMut(&mut dyn TableLike) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(table) = item.as_table_like_mut() {
        action(table)?;
        for (_, child) in table.iter_mut() {
            visit(child, action)?;
        }
    } else if let Some(tables) = item.as_array_of_tables_mut() {
        for table in tables.iter_mut() {
            action(table)?;
            for (_, child) in table.iter_mut() {
                visit(child, action)?;
            }
        }
    } else if let Some(array) = item.as_array_mut() {
        for value in array.iter_mut() {
            if let Some(table) = value.as_inline_table_mut() {
                action(table)?;
                for (_, child) in table.iter_mut() {
                    visit_value(child, action)?;
                }
            }
        }
    }
    Ok(())
}
fn visit_value(
    value: &mut Value,
    action: &mut impl FnMut(&mut dyn TableLike) -> Result<(), String>,
) -> Result<(), String> {
    let mut item = Item::Value(value.clone());
    visit(&mut item, action)?;
    if let Item::Value(updated) = item {
        *value = updated;
    }
    Ok(())
}
pub fn renamed_tag(name: &str, old: &str, new: &str) -> Option<String> {
    let suffix = if name == old {
        ""
    } else {
        name.strip_prefix(old)
            .filter(|suffix| suffix.starts_with('.'))?
    };
    let mut renamed = new.to_string();
    renamed.push_str(suffix);
    Some(renamed)
}

pub fn renamed_membership(
    name: Option<&str>,
    used: &mut Vec<String>,
    old: &str,
    new: &str,
) -> Result<String, &'static str> {
    let name = name.ok_or("tag names must be strings")?;
    let renamed = renamed_tag(name, old, new);
    if renamed.is_some() && new.is_empty() {
        return Err("tag is used in the open world or a cached instance");
    }
    let name = renamed.unwrap_or_else(|| name.to_string());
    if used.contains(&name) {
        return Err("rename would duplicate a tag membership");
    }
    used.push(name.clone());
    Ok(name)
}

pub fn tag_reference_changes(
    project: &Path,
    old: &str,
    new: Option<&str>,
) -> Result<Vec<FileChange>, String> {
    let mut changes = Vec::new();
    for path in authored_files(project)? {
        let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
        let mut doc = document(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        visit(doc.as_item_mut(), &mut |table| {
            let descriptor = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
            let id = descriptor.descriptor_id().to_string();
            let field_id =
                acacia_api_desc::FieldId::from_component_field(&descriptor, "names").to_string();
            for key in ["Tags", "acacia.core.Tags", id.as_str()] {
                let Some(tags) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
                    continue;
                };
                let (tags, field) = if key == id {
                    let Some(fields) = tags.get_mut("fields").and_then(Item::as_table_like_mut)
                    else {
                        continue;
                    };
                    (fields, field_id.as_str())
                } else {
                    (tags, "names")
                };
                let Some(names) = tags.get_mut(field).and_then(Item::as_array_mut) else {
                    continue;
                };
                let mut used = BTreeSet::new();
                for value in names.iter_mut() {
                    let name = value.as_str().ok_or("tag reference must be a string")?;
                    let replacement = renamed_tag(name, old, new.unwrap_or(old));
                    if replacement.is_some() && new.is_none() {
                        return Err(format!("tag '{old}' is used in {}", path.display()));
                    }
                    let changed = replacement.is_some();
                    let name = replacement.unwrap_or_else(|| name.to_string());
                    if !used.insert(name.clone()) {
                        return Err(format!(
                            "rename would duplicate tag '{name}' in {}",
                            path.display()
                        ));
                    }
                    if changed {
                        *value = Value::from(name);
                    }
                }
            }
            Ok(())
        })?;
        let after = doc.to_string().into_bytes();
        if bytes != after {
            changes.push(FileChange {
                path,
                before: Some(bytes),
                after: Some(after),
            });
        }
    }
    Ok(changes)
}

#[cfg(test)]
#[path = "tests/classification.rs"]
mod tests;

#[cfg(kani)]
#[path = "proofs/classification.rs"]
mod proofs;
