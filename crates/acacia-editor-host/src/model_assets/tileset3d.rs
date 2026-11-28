use std::path::Path;

use crate::model_meshes::MODEL_MESH_READERS;

use acacia_core::Asset;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostValue;
use acacia_node::NodeComponentRegistry;
use acacia_tilemap::tilemap3d::{
    StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D,
    TileNavigationSource, Tileset3D,
};

pub(crate) fn from_selected_model(
    session: &EditorSession,
    collision: &str,
) -> Result<EditorHostValue, String> {
    let collision = match collision {
        "box" => StoredTileCollisionKind3D::Box,
        "mesh" => StoredTileCollisionKind3D::Mesh,
        "none" => StoredTileCollisionKind3D::None,
        _ => return Err("Collision must be box, mesh or none".into()),
    };
    let snapshot = session.snapshot();
    let selected = snapshot.selected_asset_id.as_str();
    if selected.is_empty() {
        return Err("Select an imported model asset first".into());
    }
    let target = super::imported_model_targets(&snapshot.assets)
        .into_iter()
        .find(|target| target.asset_id == selected)
        .ok_or("Select an imported model with a node output")?;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == selected)
        .ok_or("The selected model is no longer available")?;
    let read_mesh = MODEL_MESH_READERS
        .iter()
        .min_by_key(|reader| reader.package)
        .ok_or("Enable the rendering3d package before reading model meshes")?
        .read;
    let project = Path::new(session.project_path());
    let mut app = crate::world_view::factory::create_world_view_app();
    let (file, warnings) = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        crate::world_view::canonicalize::load_project_node_file(
            project,
            &target.instance_path,
            &registry,
        )?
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
        let Some(mesh) = read_mesh(&app.world, entity)
            .map_err(|lack| format!("Model mesh node '{}' {lack}", node.name))?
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
            navigation: TileNavigationSource::Collision,
            navigation_area: None,
            cast_shadows: mesh.casts_shadows,
            parts: vec![StoredTilePart3D {
                mesh: mesh.mesh,
                material: mesh.material,
                translation: mesh.transform.position.to_array(),
                rotation: mesh.transform.rotation.to_array(),
                scale: mesh.transform.scale.to_array(),
            }],
            properties: Default::default(),
        });
    }
    if tiles.is_empty() {
        return Err("The model contains no mesh nodes".into());
    }
    let source = StoredTileset3D {
        type_name: Some(Tileset3D::TYPE_NAME.into()),
        tiles,
    }
    .to_source()?;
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
        [
            ("path".into(), path.into()),
            ("source".into(), source.into()),
        ]
        .into(),
    ))
}
