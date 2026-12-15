use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, TableLike, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TagMembershipRenameError {
    #[error("tag names must be strings")]
    NonStringName,
    #[error("tag is used in the open world or a cached instance")]
    TagInUse,
    #[error("rename would duplicate a tag membership")]
    DuplicateMembership,
}

#[derive(Debug, thiserror::Error)]
pub enum ClassificationError {
    #[error("{}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}: {source}", path.display())]
    InvalidUtf8 {
        path: PathBuf,
        #[source]
        source: std::str::Utf8Error,
    },
    #[error("{}: {source}", path.display())]
    ParseToml {
        path: PathBuf,
        #[source]
        source: toml_edit::TomlError,
    },
    #[error("{source}; rollback errors: {rollback_errors:?}")]
    WriteFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
        rollback_errors: Vec<String>,
    },
    #[error("{} changed since the edit was prepared", path.display())]
    FileChanged { path: PathBuf },
    #[error("{source}")]
    ReadDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("refusing to rewrite symlink {}", path.display())]
    SymlinkNotAllowed { path: PathBuf },
    #[error("tag reference must be a string")]
    TagReferenceNotString,
    #[error("tag '{tag}' is used in {}", path.display())]
    TagInUse { tag: String, path: PathBuf },
    #[error("rename would duplicate tag '{tag}' in {}", path.display())]
    DuplicateTagReference { tag: String, path: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, ClassificationError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ClassificationError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}
fn document(path: &Path, bytes: &[u8]) -> Result<DocumentMut, ClassificationError> {
    std::str::from_utf8(bytes)
        .map_err(|source| ClassificationError::InvalidUtf8 {
            path: path.to_path_buf(),
            source,
        })?
        .parse()
        .map_err(|source| ClassificationError::ParseToml {
            path: path.to_path_buf(),
            source,
        })
}
fn write(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    if let Some(bytes) = bytes {
        acacia_paths::durable_fs::atomic_write(path, bytes)?;
    } else if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

// Validate every input before writing; roll back completed writes on an I/O error.
pub fn apply_changes(changes: &[FileChange], reverse: bool) -> Result<(), ClassificationError> {
    for change in changes {
        let expected = if reverse { &change.after } else { &change.before };
        if &read(&change.path)? != expected {
            return Err(ClassificationError::FileChanged {
                path: change.path.clone(),
            });
        }
    }
    for (index, change) in changes.iter().enumerate() {
        let after = if reverse { &change.before } else { &change.after };
        if let Err(source) = write(&change.path, after.as_deref()) {
            let mut rollback_errors = Vec::new();
            for previous in changes[..index].iter().rev() {
                let before = if reverse { &previous.after } else { &previous.before };
                if let Err(error) = write(&previous.path, before.as_deref()) {
                    rollback_errors.push(error.to_string());
                }
            }
            return Err(ClassificationError::WriteFailed {
                path: change.path.clone(),
                source,
                rollback_errors,
            });
        }
    }
    Ok(())
}

pub fn authored_files(project: &Path) -> Result<Vec<PathBuf>, ClassificationError> {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), ClassificationError> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir).map_err(|source| ClassificationError::ReadDir {
            path: dir.to_path_buf(),
            source,
        })? {
            let entry = entry.map_err(|source| ClassificationError::ReadDir {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|source| ClassificationError::ReadDir {
                path: path.clone(),
                source,
            })?;
            if kind.is_symlink() {
                return Err(ClassificationError::SymlinkNotAllowed { path });
            }
            if kind.is_dir() {
                walk(&path, files)?;
            } else if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("acacia" | "acaciadata")
            ) {
                files.push(path);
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
    action: &mut impl FnMut(&mut dyn TableLike) -> Result<(), ClassificationError>,
) -> Result<(), ClassificationError> {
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
    action: &mut impl FnMut(&mut dyn TableLike) -> Result<(), ClassificationError>,
) -> Result<(), ClassificationError> {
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
        name.strip_prefix(old).filter(|suffix| suffix.starts_with('.'))?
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
) -> Result<String, TagMembershipRenameError> {
    let name = name.ok_or(TagMembershipRenameError::NonStringName)?;
    let renamed = renamed_tag(name, old, new);
    if renamed.is_some() && new.is_empty() {
        return Err(TagMembershipRenameError::TagInUse);
    }
    let name = renamed.unwrap_or_else(|| name.to_string());
    if used.contains(&name) {
        return Err(TagMembershipRenameError::DuplicateMembership);
    }
    used.push(name.clone());
    Ok(name)
}

pub fn tag_reference_changes(
    project: &Path,
    old: &str,
    new: Option<&str>,
) -> Result<Vec<FileChange>, ClassificationError> {
    let mut changes = Vec::new();
    for path in authored_files(project)? {
        let bytes = std::fs::read(&path).map_err(|source| ClassificationError::Read {
            path: path.clone(),
            source,
        })?;
        let mut doc = document(&path, &bytes)?;
        visit(doc.as_item_mut(), &mut |table| {
            let descriptor = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
            let id = descriptor.descriptor_id().to_string();
            let field_id = acacia_api_desc::FieldId::from_component_field(&descriptor, "names").to_string();
            for key in ["Tags", "acacia.core.Tags", id.as_str()] {
                let Some(tags) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
                    continue;
                };
                let (tags, field) = if key == id {
                    let Some(fields) = tags.get_mut("fields").and_then(Item::as_table_like_mut) else {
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
                    let name = value.as_str().ok_or(ClassificationError::TagReferenceNotString)?;
                    let replacement = renamed_tag(name, old, new.unwrap_or(old));
                    if replacement.is_some() && new.is_none() {
                        return Err(ClassificationError::TagInUse {
                            tag: old.to_owned(),
                            path: path.clone(),
                        });
                    }
                    let changed = replacement.is_some();
                    let name = replacement.unwrap_or_else(|| name.to_string());
                    if !used.insert(name.clone()) {
                        return Err(ClassificationError::DuplicateTagReference {
                            tag: name,
                            path: path.clone(),
                        });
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
