use super::*;

pub(super) fn package_aware_manifest(project_root: &Path) -> Result<DescriptorManifest, String> {
    let manifest = std::fs::read_to_string(project_root.join("acacia.toml"))
        .map_err(|error| error.to_string())?;
    if manifest.contains(r#""acacia-import-aseprite""#) {
        Ok(audio_listener_manifest())
    } else {
        Ok(DescriptorManifest::new())
    }
}

pub(super) fn reject_after_staged_registry_refresh(
    project_root: &Path,
) -> Result<DescriptorManifest, String> {
    let staging = project_root.join(".acacia/imports/staging");
    let staged_writes = std::fs::read_dir(&staging)
        .map_err(|error| format!("candidate registry write was not staged: {error}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    if staged_writes.len() != 1 || !staged_writes[0].path().is_dir() {
        return Err(format!(
            "expected one staged registry write, found {}",
            staged_writes.len()
        ));
    }
    Err("candidate manifest rejected after staged registry refresh".to_string())
}

pub(super) fn import_store_tree(project_root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn visit(root: &Path, directory: &Path, entries: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut children = std::fs::read_dir(directory)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let file_type = child.file_type().unwrap();
            if file_type.is_dir() {
                entries.push((relative, None));
                visit(root, &path, entries);
            } else {
                assert!(file_type.is_file(), "import store entries must be files");
                entries.push((relative, Some(std::fs::read(path).unwrap())));
            }
        }
    }

    let root = acacia_asset::ProjectImportStore::open(project_root)
        .unwrap()
        .root()
        .to_path_buf();
    let mut entries = Vec::new();
    visit(&root, &root, &mut entries);
    entries
}
