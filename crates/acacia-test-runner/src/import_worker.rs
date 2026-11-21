use std::{fs, path::Path};

pub fn stage_fresh_import_worker(project: &Path) {
    let image_path =
        acacia_project::native_plugins::play_image::image_root(project).join("tests/current.json");
    let image: acacia_project::native_plugins::play_image::ProjectPlayImage =
        serde_json::from_slice(&fs::read(&image_path).expect("fresh discovery image record"))
            .expect("project Play image metadata");
    let filename = format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX);
    let source = image.executable.with_file_name(&filename);
    let host = std::env::current_exe().unwrap();
    let destination = host.with_file_name(filename);
    // Production builds resolve their worker beside the invoking host. Use the
    // worker discovery just built, preserving the production resolution path.
    fs::copy(&source, &destination).unwrap_or_else(|error| {
        panic!(
            "stage freshly compiled import worker {}: {error}",
            source.display()
        )
    });
}
