//! The primitive meshes the editor creates without a modeling tool: a cube,
//! sphere, plane or capsule written as a mesh asset and imported, offered as
//! the shapes of the editor's "primitive-mesh" asset template.

use acacia_core::AssetId;
use acacia_editor::package::NewAssetTemplateProvider;
use acacia_editor::project::{
    EditorProjectError, import_project_asset, normalize_asset_stem, open_project_dir_from_state,
};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

const PRIMITIVE_MESH: NewAssetTemplateProvider = NewAssetTemplateProvider {
    package: "acacia-rendering3d",
    kind: "primitive-mesh",
    folder: "meshes",
    name: |_, shape| Some(primitive_mesh_name(shape).into()),
    create,
};

/// The name a new mesh of `shape` starts from.
fn primitive_mesh_name(shape: &str) -> &'static str {
    match shape {
        "cube" => "Cube",
        "sphere" => "Sphere",
        "plane" => "Plane",
        "capsule" => "Capsule",
        _ => "Mesh",
    }
}

/// Create a `shape` mesh asset called `name`; the path it was written to.
fn create(
    session: &mut EditorSession,
    shape: &str,
    name: &str,
) -> (EditorCommandResult, Option<String>) {
    let outcome = session
        .edit_context()
        .project(|service, state| create_primitive_mesh_asset(service, state, shape, name));
    match outcome {
        Ok((path, _)) => (
            EditorCommandResult::succeeded(
                format!("Created {shape} mesh asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Some(path),
        ),
        Err(err) => (
            session
                .edit_context()
                .report("Primitive create failed", "assets", err),
            None,
        ),
    }
}

/// Generate a primitive mesh (cube/sphere/plane/capsule), write it to
/// `assets/meshes/<name>.mesh` in the ACM runtime format, and import it so it
/// becomes a fully loadable `Mesh` asset (cache + registry). Returns the new
/// asset's project-relative path and id. This lets the editor create geometry
/// without an external modeling tool.
fn create_primitive_mesh_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    shape: &str,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let mesh = match shape {
        "cube" => acacia_mesh::cube_mesh(),
        "sphere" => acacia_mesh::sphere_mesh(32, 16),
        "plane" => acacia_mesh::plane_mesh(),
        "capsule" => acacia_mesh::capsule_mesh(32, 8),
        other => return Err(EditorProjectError::UnsupportedPrimitive(other.to_string())),
    };
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/meshes/{stem}.mesh");
    let mesh_path = project_dir.join(&relative_path);
    if mesh_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            mesh_path.display().to_string(),
        ));
    }
    if let Some(parent) = mesh_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = acacia_mesh::encode_mesh(&mesh)
        .map_err(|error| EditorProjectError::AssetEncodeFailed(error.to_string()))?;
    std::fs::write(&mesh_path, bytes)?;
    let asset_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(id) => id,
        Err(err) => {
            let _ = std::fs::remove_file(&mesh_path);
            return Err(err);
        }
    };
    state.report_info(format!("Created {shape} mesh {stem}."), "assets");
    Ok((relative_path, asset_id))
}

#[cfg(test)]
#[path = "tests/primitive_meshes.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PRIMITIVE_MESH);
}
