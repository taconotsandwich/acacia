//! The primitive meshes the editor creates without a modeling tool: a cube,
//! sphere, plane or capsule written as a mesh asset and imported, offered as
//! the shapes of the editor's "primitive-mesh" asset template.

use acacia_core::AssetId;
use acacia_editor::package::NewAssetTemplateProvider;
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, create_project_asset, normalize_asset_stem,
};
use acacia_editor::session::edit_context::ASSET_META_REFRESH_HINTS;
use acacia_editor::session::{EditorCommandResult, EditorSession};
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

/// Create a `shape` mesh asset called `name` as one undo step; the path it was
/// written to.
fn create(session: &mut EditorSession, shape: &str, name: &str) -> (EditorCommandResult, Option<String>) {
    let outcome = session
        .edit_context()
        .project(|service, state| create_primitive_mesh_asset(service, state, shape, name));
    let (result, created) = session.edit_context().commit_with(
        outcome,
        "assets",
        &ASSET_META_REFRESH_HINTS,
        |_, (path, _)| {
            (
                format!("Created {shape} mesh asset {path}."),
                format!("{path} is already there."),
            )
        },
        |_, _| {},
        |session, err| session.edit_context().report("Primitive create failed", "assets", err),
    );
    (result, created.map(|(path, _)| path))
}

/// Generate a primitive mesh (cube/sphere/plane/capsule), write it to
/// `assets/meshes/<name>.mesh` in the ACM runtime format, and import it so it
/// becomes a fully loadable `Mesh` asset (cache + registry), as one undo step.
/// Returns the step and the new asset's project-relative path and id. This
/// lets the editor create geometry without an external modeling tool.
fn create_primitive_mesh_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    shape: &str,
    name: &str,
) -> Result<(AssetFilesystemOperation, (String, AssetId)), EditorProjectError> {
    let mesh = match shape {
        "cube" => acacia_mesh::cube_mesh(),
        "sphere" => acacia_mesh::sphere_mesh(32, 16),
        "plane" => acacia_mesh::plane_mesh(),
        "capsule" => acacia_mesh::capsule_mesh(32, 8),
        other => return Err(EditorProjectError::UnsupportedPrimitive(other.to_string())),
    };
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/meshes/{stem}.mesh");
    let bytes =
        acacia_mesh::encode_mesh(&mesh).map_err(|error| EditorProjectError::AssetEncodeFailed(error.to_string()))?;
    let (operation, asset_id) = create_project_asset(service, state, &relative_path, &bytes)?;
    state.report_info(format!("Created {shape} mesh {stem}."), "assets");
    Ok((operation, (relative_path, asset_id)))
}

#[cfg(test)]
#[path = "tests/primitive_meshes.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PRIMITIVE_MESH);
}
