use crate::viewport_contract::ViewportRenderer;
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;
use std::path::{Path, PathBuf};

pub fn project_supports_render(project_root: &Path) -> bool {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(err) => {
            tracing::warn!(
                "failed to load project manifest while checking render startup support: {err}"
            );
            return true;
        }
    };
    match manifest.resolve_engine_packages() {
        Ok(packages) => packages.contains("acacia-rendering"),
        Err(err) => {
            tracing::warn!(
                "failed to resolve project packages while checking render startup support: {err}"
            );
            true
        }
    }
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the session.
pub fn load_initial_world(session: &EditorSession) -> Result<Option<NodeFile>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        let world = acacia_node::parse_node_file(&text)
            .map_err(|err| format!("failed to parse ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        return Ok(Some(world));
    }
    match session.to_node_file() {
        Ok(world) => Ok(Some(world)),
        Err(err) => Err(format!("could not serialize the editor world: {err}")),
    }
}

pub fn configure_viewport_project_assets(
    renderer: &mut ViewportRenderer,
    project_root: &Path,
) -> Result<(), String> {
    match project_runtime_data_dir(project_root) {
        Some(data_dir) => {
            renderer.mount_asset_data_dir(data_dir.clone()).map_err(|err| {
                format!(
                    "failed to mount viewport asset data at {}: {err}",
                    data_dir.display()
                )
            })?;
            Ok(())
        }
        None => Err(format!(
            "no built runtime asset data found under {}; imported 2D assets will not resolve until the project is built",
            project_root.join("builds").display()
        )),
    }
}

fn project_runtime_data_dir(project_root: &Path) -> Option<PathBuf> {
    let triple = host_target_triple()?;
    let build_root = project_root.join("builds").join(triple);
    [build_root.join("dev/data"), build_root.join("release/data")]
        .into_iter()
        .find(|dir| dir.join("catalog.bin").exists())
}

fn host_target_triple() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => Some("aarch64-apple-darwin"),
        ("x86_64", "macos") => Some("x86_64-apple-darwin"),
        ("aarch64", "linux") => Some("aarch64-unknown-linux-gnu"),
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        ("x86_64", "windows") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}
