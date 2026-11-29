use std::path::Path;

pub fn write_render_project(root: &Path, packages: &str) {
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"scene-view\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}
