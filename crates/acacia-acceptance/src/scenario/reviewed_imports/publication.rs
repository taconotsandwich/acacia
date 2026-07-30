use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_asset::{hash_file, ImportTarget, ProjectImportStore, Sha256Digest};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct PublicationProjection {
    generation: Option<Sha256Digest>,
    registry: String,
    manifest: Option<String>,
    filesystem: Vec<FilesystemEntry>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct PublicationCounts {
    pub(super) registry: u64,
    pub(super) manifest: u64,
    pub(super) objects: u64,
    pub(super) imported_sources: u64,
    pub(super) dependencies: u64,
    pub(super) staging: u64,
}

impl PublicationProjection {
    pub(in crate::scenario) fn capture(project: &Path) -> Result<Self, String> {
        let store = ProjectImportStore::open(project)
            .map_err(|error| format!("project import store projection: {error}"))?;
        let manifest = store
            .manifest(&ImportTarget::default())
            .map(|manifest| manifest.to_toml())
            .transpose()
            .map_err(|error| format!("serialize projected manifest: {error}"))?;
        let mut filesystem = Vec::new();
        for relative in [
            Path::new(".acacia/imports/HEAD"),
            Path::new(".acacia/imports/objects"),
            Path::new(".acacia/imports/staging"),
            Path::new("assets/imported"),
        ] {
            project_tree(project, relative, &mut filesystem)?;
        }
        Ok(Self {
            generation: store.generation_sha256().cloned(),
            registry: store
                .registry()
                .to_toml()
                .map_err(|error| format!("serialize projected registry: {error}"))?,
            manifest,
            filesystem,
        })
    }
}

impl PublicationCounts {
    pub(super) fn capture(project: &Path) -> Result<Self, String> {
        let store = ProjectImportStore::open(project)
            .map_err(|error| format!("open rejected-import publication store: {error}"))?;
        let manifest = store.manifest(&ImportTarget::default());
        let dependencies = manifest
            .into_iter()
            .flat_map(|manifest| manifest.all_records())
            .map(|record| {
                record.action.source_inputs().len() as u64
                    + record.action.asset_dependencies().len() as u64
            })
            .sum();
        Ok(Self {
            registry: store.registry().all_entries().len() as u64,
            manifest: manifest.map_or(0, |manifest| manifest.len() as u64),
            objects: regular_file_count(&project.join(".acacia/imports/objects"))?,
            imported_sources: regular_file_count(&project.join("assets/imported"))?,
            dependencies,
            staging: regular_file_count(&project.join(".acacia/imports/staging"))?,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FilesystemEntry {
    relative_path: String,
    kind: &'static str,
    digest_or_target: Option<String>,
}

fn project_tree(
    project: &Path,
    relative: &Path,
    output: &mut Vec<FilesystemEntry>,
) -> Result<(), String> {
    let path = project.join(relative);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            output.push(FilesystemEntry {
                relative_path: path_text(relative),
                kind: "absent",
                digest_or_target: None,
            });
            return Ok(());
        }
        Err(error) => {
            return Err(format!(
                "inspect publication path {}: {error}",
                path.display()
            ))
        }
    };
    if metadata.file_type().is_symlink() {
        output.push(FilesystemEntry {
            relative_path: path_text(relative),
            kind: "symlink",
            digest_or_target: Some(path_text(
                &fs::read_link(&path)
                    .map_err(|error| format!("read symlink {}: {error}", path.display()))?,
            )),
        });
        return Ok(());
    }
    if metadata.is_file() {
        output.push(FilesystemEntry {
            relative_path: path_text(relative),
            kind: "file",
            digest_or_target: Some(
                hash_file(&path)
                    .map_err(|error| format!("hash {}: {error}", path.display()))?
                    .to_string(),
            ),
        });
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(format!(
            "publication path {} has an unsupported file type",
            path.display()
        ));
    }
    output.push(FilesystemEntry {
        relative_path: path_text(relative),
        kind: "directory",
        digest_or_target: None,
    });
    let mut children = fs::read_dir(&path)
        .map_err(|error| format!("read publication directory {}: {error}", path.display()))?
        .map(|entry| entry.map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(std::fs::DirEntry::file_name);
    for child in children {
        project_tree(project, &relative.join(child.file_name()), output)?;
    }
    Ok(())
}

fn regular_file_count(root: &Path) -> Result<u64, String> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(format!("inspect {}: {error}", root.display())),
    };
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "publication count root {} must not be a symlink",
            root.display()
        ));
    }
    if metadata.is_file() {
        return Ok(1);
    }
    if !metadata.is_dir() {
        return Err(format!(
            "publication count root {} has an unsupported file type",
            root.display()
        ));
    }
    let mut pending = vec![PathBuf::from(root)];
    let mut count = 0_u64;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("read {}: {error}", directory.display()))?
        {
            let entry = entry.map_err(|error| error.to_string())?;
            let metadata = entry
                .file_type()
                .map_err(|error| format!("inspect {}: {error}", entry.path().display()))?;
            if metadata.is_symlink() {
                return Err(format!(
                    "publication tree entry {} must not be a symlink",
                    entry.path().display()
                ));
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| "publication file count overflowed".to_owned())?;
            }
        }
    }
    Ok(count)
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
