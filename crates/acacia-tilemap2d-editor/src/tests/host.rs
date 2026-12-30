use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::{AssetId, FilterMode, Rect};
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, routes::route_spec};
use acacia_render2d::{SpriteAlphaEncoding, StoredAtlasEntry, StoredTextureAtlas};
use acacia_tilemap::tileset::{StoredTileDef2D, StoredTileset2D};
use acacia_tilemap_editor::routes::api;
use glam::Vec2;
use serde_json::{Value, json};

fn register_both() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_tilemap_editor::register(registry);
        crate::register(registry);
    });
}

fn encode_aval<T: serde::Serialize>(value: &T) -> Vec<u8> {
    let binary_value = acacia_binary::to_value(value).unwrap();
    acacia_binary::binary_value::encode(&binary_value).unwrap()
}

fn publish_primary(project: &Path, source: &str, type_name: &str, bytes: &[u8]) -> AssetId {
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source(source, type_name)
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(id, AssetKey::project(source).unwrap(), hash_bytes(bytes)).unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test-tileset",
            "1",
            "1",
            "acacia-tilemap2d-editor-tests",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: type_name.to_owned(),
                object_sha256: object,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    id
}

#[test]
fn dimension_2d_handler_dispatches_tile_data_path_validation_and_tileset_sprite_previews() {
    register_both();
    let mut session = EditorSession::new();
    let new_data = EditorHostRequest::new(api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "2d".into())
        .with_argument("request", r#"{"operation":{"kind":"new"}}"#.into());
    let answered = EditorHost::new().dispatch(&mut session, new_data.clone());
    assert!(answered.is_success(), "{answered:?}");
    assert_eq!(
        EditorHost::new().answer_query(
            &session.snapshot(),
            route_spec(api::EDITOR_SESSION_TILE_DATA_QUERY).unwrap().route,
            &new_data
        ),
        answered
    );

    let path_without_world = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH)
            .with_argument("dimension", "2d".into())
            .with_argument("stem", "Ground".into()),
    );
    assert_eq!(path_without_world.error.unwrap().kind, EditorHostErrorKind::State);

    let tiles_without_project = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_TILESET_GET_TILES)
            .with_argument("dimension", "2d".into())
            .with_argument("id", AssetId::NIL.to_string().into()),
    );
    let err = tiles_without_project.error.unwrap();
    assert_eq!(err.kind, EditorHostErrorKind::Asset);
    assert_eq!(err.message, "No project is open");

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let texture_id = AssetId::new();
    let grass_sprite = AssetId::new();
    let stone_sprite = AssetId::new();

    let grass_rect = Rect::from_min_max(Vec2::new(0.0, 0.0), Vec2::new(16.0, 16.0));
    let stone_rect = Rect::from_min_max(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0));

    let atlas = StoredTextureAtlas {
        texture: texture_id,
        width: 32,
        height: 16,
        key: "terrain".into(),
        sprites: vec![
            StoredAtlasEntry {
                name: "grass".into(),
                sprite_id: grass_sprite,
                rect: grass_rect,
                pivot: [0.5, 0.5],
            },
            StoredAtlasEntry {
                name: "stone".into(),
                sprite_id: stone_sprite,
                rect: stone_rect,
                pivot: [0.5, 0.5],
            },
        ],
        filter_mode: FilterMode::Nearest,
        alpha_mode: SpriteAlphaEncoding::Premultiplied,
    };
    let atlas_id = publish_primary(
        &project,
        "assets/terrain.atlas",
        "acacia.render2d.textureatlas",
        &encode_aval(&atlas),
    );
    let tileset = StoredTileset2D {
        atlas: atlas_id,
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![
            StoredTileDef2D {
                sprite_rect: grass_rect,
                anchor: None,
                collision: None,
                navigation: None,
                properties: Default::default(),
                animation: Vec::new(),
                auto_tile: None,
            },
            StoredTileDef2D {
                sprite_rect: stone_rect,
                anchor: None,
                collision: None,
                navigation: None,
                properties: Default::default(),
                animation: Vec::new(),
                auto_tile: None,
            },
        ],
        auto_tile_sets: Vec::new(),
    };
    let tileset_id = publish_primary(
        &project,
        "assets/terrain.tileset",
        "acacia.tilemap.tileset",
        &encode_aval(&tileset),
    );

    let mut snapshot = session.snapshot();
    snapshot.project_path = project.to_string_lossy().into_owned();
    let tiles_request = EditorHostRequest::new(api::EDITOR_SESSION_TILESET_GET_TILES)
        .with_argument("dimension", "2d".into())
        .with_argument("id", tileset_id.to_string().into());
    let tiles_response = EditorHost::new().answer_query(
        &snapshot,
        route_spec(api::EDITOR_SESSION_TILESET_GET_TILES).unwrap().route,
        &tiles_request,
    );
    assert!(tiles_response.is_success(), "{tiles_response:?}");
    let payload: Value = serde_json::from_str(tiles_response.value.unwrap().as_str().unwrap()).unwrap();
    assert_eq!(payload["tileSize"], json!([16, 16]));
    assert!(payload.get("pixelsPerUnit").is_none());
    let tiles = payload["tiles"].as_array().unwrap();
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0]["id"], json!(0));
    assert_eq!(tiles[0]["name"], json!("grass"));
    assert_eq!(tiles[0]["preview"], json!(grass_sprite.to_string()));
    assert_eq!(tiles[0]["spriteRect"], json!([0.0, 0.0, 16.0, 16.0]));
    assert_eq!(tiles[1]["id"], json!(1));
    assert_eq!(tiles[1]["name"], json!("stone"));
    assert_eq!(tiles[1]["preview"], json!(stone_sprite.to_string()));
}

#[test]
fn undecodable_atlas_reports_failed_load_and_returns_asset_error() {
    register_both();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let atlas_id = publish_primary(
        &project,
        "assets/broken.atlas",
        "acacia.render2d.textureatlas",
        b"corrupted atlas bytes",
    );
    let tileset = StoredTileset2D {
        atlas: atlas_id,
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![StoredTileDef2D {
            sprite_rect: Rect::from_min_max(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision: None,
            navigation: None,
            properties: Default::default(),
            animation: Vec::new(),
            auto_tile: None,
        }],
        auto_tile_sets: Vec::new(),
    };
    let tileset_id = publish_primary(
        &project,
        "assets/broken.tileset",
        "acacia.tilemap.tileset",
        &encode_aval(&tileset),
    );

    let tiles_request = EditorHostRequest::new(api::EDITOR_SESSION_TILESET_GET_TILES)
        .with_argument("dimension", "2d".into())
        .with_argument("id", tileset_id.to_string().into());
    let mut failed_loads = Vec::new();
    let response = crate::tileset_tiles::answer(&project.to_string_lossy(), &tiles_request, &mut |failed| {
        failed_loads.push(failed)
    });
    assert!(
        !response.is_success(),
        "undecodable atlas must fail instead of returning empty previews: {response:?}"
    );
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert_eq!(failed_loads.len(), 1, "expected one failed load for the broken atlas");
    assert_eq!(failed_loads[0].asset_id, atlas_id);
}
