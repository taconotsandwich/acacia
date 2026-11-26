use super::*;

fn enable_test_engine_package(project_dir: &std::path::Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

#[cfg(feature = "graph")]
mod animation_inspection;
mod clip_preview;
mod clip_source;
mod montage_preview;
mod motion_database;
mod retarget_preview;
#[cfg(all(feature = "animation2d", feature = "graph"))]
mod sprite_preview_inspection;
mod timing;
