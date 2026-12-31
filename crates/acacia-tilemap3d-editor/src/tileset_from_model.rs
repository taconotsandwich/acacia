//! A Tileset3D source built from the selected imported model, one tile per
//! mesh node, read through the editor host's World View app and the model
//! mesh reader of the package that draws meshes.

use std::path::Path;

use acacia_asset::{ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_core::Asset;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostValue;
use acacia_node::{NodeComponentRegistry, NodeError};
use acacia_tilemap3d::{
    StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D, TileNavigationSource3D, Tileset3D,
};

pub(crate) fn from_selected_model(session: &EditorSession, collision: &str) -> Result<EditorHostValue, String> {
    let collision = match collision {
        "box" => StoredTileCollisionKind3D::Box,
        "mesh" => StoredTileCollisionKind3D::Mesh,
        "none" => StoredTileCollisionKind3D::None,
        _ => return Err("Collision must be box, mesh or none".into()),
    };
    let assets = session.assets();
    let selected = session.editor_state().selected_asset_id();
    if selected.is_empty() {
        return Err("Select an imported model asset first".into());
    }
    // An imported model is a top-level (no `#`) Mesh/Model entry that
    // carries a `<path>#node.acacia` sibling, the rule the editor host's
    // model thumbnails follow.
    let instance_path = assets
        .iter()
        .find(|asset| asset.id == selected)
        .filter(|asset| !asset.path.contains('#'))
        .filter(|asset| matches!(asset.kind.as_str(), "acacia.mesh.mesh" | "acacia.asset.model"))
        .map(|asset| format!("{}#node.acacia", asset.path))
        .filter(|sibling| assets.iter().any(|other| &other.path == sibling))
        .ok_or("Select an imported model with a node output")?;
    let asset = assets
        .iter()
        .find(|asset| asset.id == selected)
        .ok_or("The selected model is no longer available")?;
    let read_mesh = acacia_editor_protocol::editor_registry()
        .entries::<acacia_editor_host::model_meshes::ModelMeshReader>()
        .iter()
        .min_by_key(|reader| reader.package)
        .ok_or("Enable the rendering3d package before reading model meshes")?
        .read;
    let project = Path::new(session.project_path());
    let mut app = acacia_editor_host::world_view::factory::create_world_view_app();
    let (file, warnings) = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        let resolver = ProjectNodeInstanceSourceResolver::open(project, ImportTarget::default())
            .map_err(|error| format!("project import store load failed: {error}"))?;
        let source = match resolver
            .resolve(&instance_path)
            .map_err(|error| NodeError::IO(error).to_string())?
        {
            ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source),
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read::read_binary(&bytes)
                .inspect_err(|error| {
                    if let Some(failed) = resolver.failed_load(&instance_path, error.to_string()) {
                        session.editor_state().report_failed_load(failed);
                    }
                }),
        }
        .map_err(|error| error.to_string())?;
        let mut failed_loads = Vec::new();
        let canonical = acacia_editor_host::world_view::canonicalize::canonicalize_project_node_file(
            &source,
            &registry,
            false,
            project,
            &mut failed_loads,
        );
        for failed in failed_loads {
            session.editor_state().report_failed_load(failed);
        }
        canonical.map_err(|error| error.to_string())?
    };
    if !warnings.is_empty() {
        return Err(warnings.join("\n"));
    }
    let loaded = acacia_node::load_node_file_into_world_with_sources(&mut app.world, &file)
        .map_err(|error| error.to_string())?;
    if !loaded.load.warnings.is_empty() {
        return Err(loaded.load.warnings.join("\n"));
    }
    let mut tiles = Vec::new();
    for node in &file.nodes {
        let Some(&entity) = loaded.source_entities.get(&node.id) else {
            return Err(format!("Model node '{}' was not loaded", node.name));
        };
        let Some(mesh) =
            read_mesh(&app.world, entity).map_err(|lack| format!("Model mesh node '{}' {lack}", node.name))?
        else {
            continue;
        };
        tiles.push(StoredTileDef3D {
            id: u32::try_from(tiles.len()).map_err(|_| "The model has too many mesh nodes")?,
            name: node.name.to_string(),
            preview: None,
            collision,
            collision_box: None,
            collision_mesh: None,
            navigation: TileNavigationSource3D::Collision,
            navigation_area: None,
            shadow_casting_mode: mesh.shadow_casting_mode,
            parts: vec![StoredTilePart3D {
                mesh: mesh.mesh,
                material: mesh.material,
                translation: mesh.transform.position().to_array(),
                rotation: mesh.transform.rotation().to_array(),
                scale: mesh.transform.scale().to_array(),
            }],
            properties: Default::default(),
            auto_tile: None,
            scene: None,
            draw: true,
        });
    }
    if tiles.is_empty() {
        return Err("The model contains no mesh nodes".into());
    }
    let source = StoredTileset3D {
        type_name: Some(Tileset3D::TYPE_NAME.into()),
        tiles,
        auto_tile_sets: Vec::new(),
    }
    .to_source()
    .map_err(|error| error.to_string())?;
    let model = Path::new(&asset.path);
    let folder = model
        .parent()
        .and_then(|folder| folder.to_str())
        .ok_or("The model has no source folder")?;
    let stem = model
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("The model has no source name")?;
    let path = session
        .unique_asset_path(&format!("{folder}/{stem}-tileset3d.acaciadata"))
        .map_err(|error| error.to_string())?;
    Ok(EditorHostValue::Object(
        [("path".into(), path.into()), ("source".into(), source.into())].into(),
    ))
}
