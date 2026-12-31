use super::*;

fn enable_test_engine_package(project_dir: &std::path::Path, package: &str) {
    let manifests: Vec<_> = std::fs::read_dir(project_dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name()?.to_str()?;
            (!name.starts_with('.') && name.ends_with(".acaprj") && path.is_file()).then_some(path)
        })
        .collect();
    assert_eq!(manifests.len(), 1, "expected one .acaprj in {}", project_dir.display());
    let manifest_path = &manifests[0];
    let mut manifest = std::fs::read_to_string(manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"].as_array_mut().unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

#[cfg(feature = "graph")]
mod animation_inspection;
mod clip_preview;
mod clip_source;
mod creation;
mod montage_preview;
mod motion_database;
mod retarget_preview;
#[cfg(feature = "animation2d")]
mod sprite_preview_inspection;
mod timing;
