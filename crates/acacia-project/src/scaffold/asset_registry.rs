use std::path::Path;

use super::templates::DEFAULT_MATERIAL;
use super::ProjectError;

/// Ensure `assets/materials/default.acaciadata` exists in the project.
/// Creates it from the default template if missing. Used at editor load time
/// so existing projects get the default material automatically.
pub fn ensure_default_material(project_dir: &Path) -> Result<std::path::PathBuf, ProjectError> {
    let mat_dir = project_dir.join("assets/materials");
    let mat_path = mat_dir.join("default.acaciadata");
    if mat_path.exists() {
        return Ok(mat_path);
    }
    std::fs::create_dir_all(&mat_dir)?;
    std::fs::write(&mat_path, DEFAULT_MATERIAL)?;
    Ok(mat_path)
}

/// Extract the `type = "..."` header value from a `.acaciadata` file body.
/// Every `.acaciadata` declares its type on its first non-empty line.
pub(super) fn acaciadata_type(body: &str) -> Option<&str> {
    let first = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    let value = first
        .strip_prefix("type")?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    value.strip_prefix('"')?.strip_suffix('"')
}

/// Build the `assets.registry` TOML for the given `(path, id)` entries.
///
/// `.acaciadata` assets must carry an explicit `type_name`: their extension is
/// ambiguous (unlike `.png`/`.glb`, whose type the build derives from the
/// extension), so the content-group packer rejects `.acaciadata` entries that
/// lack one. The value is read back from each asset's own `type` header so the
/// registry stays in sync with the files — callers must therefore write the
/// `.acaciadata` files before calling this.
///
/// `path` is spelled relative to the assets directory (e.g. `rendering/...`),
/// matching how the import pipeline keys assets; the on-disk read therefore
/// resolves it under `<project_dir>/assets`.
pub(super) fn asset_registry_toml(
    project_dir: &Path,
    entries: &[(&str, uuid::Uuid)],
) -> std::io::Result<String> {
    let mut content = String::new();
    for (path, id) in entries {
        content.push_str("[[assets]]\n");
        content.push_str("id = \"");
        content.push_str(&id.to_string());
        content.push_str("\"\n");
        content.push_str("path = \"");
        content.push_str(path);
        content.push_str("\"\n");
        if path.ends_with(".acaciadata") {
            let body = std::fs::read_to_string(project_dir.join("assets").join(path))?;
            if let Some(type_name) = acaciadata_type(&body) {
                content.push_str("type_name = \"");
                content.push_str(type_name);
                content.push_str("\"\n");
            }
        }
        content.push('\n');
    }
    Ok(content)
}
