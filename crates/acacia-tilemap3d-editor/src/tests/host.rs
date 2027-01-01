use acacia_core::Vector3Int;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostValue,
    routes::{PackageRoute, Route, route_spec},
};
use acacia_tilemap_editor::routes::api as shared_api;

use crate::routes::ROUTES;

fn route(api: &str) -> PackageRoute {
    let Route::Package(route) = route_spec(api).unwrap().route else {
        panic!("{api} must be a package route");
    };
    route
}

fn encode_aval<T: serde::Serialize>(value: &T) -> Vec<u8> {
    let binary_value = acacia_binary::to_value(value).unwrap();
    acacia_binary::binary_value::encode(&binary_value).unwrap()
}

fn new_tile_data() -> EditorHostRequest {
    EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "3d".into())
        .with_argument(
            "request",
            EditorHostValue::String(r#"{"operation":{"kind":"new"}}"#.into()),
        )
}

#[test]
fn every_3d_route_is_registered_as_a_tilemap3d_package_route() {
    crate::initialize_editor_registry();
    for spec in ROUTES {
        assert_eq!(route(spec.api).package, "acacia-tilemap3d", "{}", spec.api);
    }
}

#[test]
fn tile_data_answers_for_dimension_3d_through_the_shared_host() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let answered = EditorHost::new().dispatch(&mut session, new_tile_data());
    assert!(answered.is_success(), "{answered:?}");
    assert_eq!(
        EditorHost::new().answer_query(
            &session.snapshot(),
            route_spec(shared_api::EDITOR_SESSION_TILE_DATA_QUERY).unwrap().route,
            &new_tile_data()
        ),
        answered
    );
}

#[test]
fn the_tileset_query_reports_a_missing_project_for_dimension_3d() {
    crate::initialize_editor_registry();
    let id = acacia_core::AssetId::NIL.to_string();
    let request = EditorHostRequest::new(shared_api::EDITOR_SESSION_TILESET_GET_TILES)
        .with_argument("dimension", "3d".into())
        .with_argument("id", id.into());
    let response = EditorHost::new().dispatch(&mut EditorSession::new(), request);
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert_eq!(error.message, "No project is open");
}

#[test]
fn a_tile_data_path_needs_a_saved_world_and_a_stem() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let api = shared_api::EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH;
    let request = EditorHostRequest::new(api)
        .with_argument("dimension", "3d".into())
        .with_argument("stem", "tiles".into());
    let snapshot_response =
        EditorHost::new().answer_query(&session.snapshot(), route_spec(api).unwrap().route, &request);
    assert_eq!(snapshot_response.error.unwrap().kind, EditorHostErrorKind::MissingRoute);
    let response = EditorHost::new().dispatch(&mut session, request);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::State);
    let missing = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(api).with_argument("dimension", "3d".into()),
    );
    assert_eq!(missing.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[test]
fn set_batch_3d_applies_edits_in_order_and_rejects_invalid_orientation() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let created = EditorHost::new().dispatch(&mut session, new_tile_data());
    assert!(created.is_success(), "{created:?}");
    let bytes: String = serde_json::from_str(created.value.unwrap().as_str().unwrap()).unwrap();

    let batch = EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "3d".into())
        .with_argument(
            "request",
            serde_json::json!({
                "bytes": bytes,
                "operation": {
                    "kind": "setBatch",
                    "edits": [
                        [0, 0, 0, 3, 5],
                        [2, 1, -1, 7, 12],
                        [0, 0, 0, -1, 0]
                    ]
                }
            })
            .to_string()
            .into(),
        );
    let updated = EditorHost::new().dispatch(&mut session, batch);
    assert!(updated.is_success(), "{updated:?}");
    let updated_bytes: String = serde_json::from_str(updated.value.unwrap().as_str().unwrap()).unwrap();

    let count = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
            .with_argument("dimension", "3d".into())
            .with_argument(
                "request",
                serde_json::json!({"bytes": updated_bytes, "operation": {"kind": "count"}})
                    .to_string()
                    .into(),
            ),
    );
    assert_eq!(count.value.unwrap().as_str().unwrap(), "1");

    let invalid = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
            .with_argument("dimension", "3d".into())
            .with_argument(
                "request",
                serde_json::json!({
                    "bytes": updated_bytes,
                    "operation": {"kind": "setBatch", "edits": [[0, 0, 0, 1, 24]]}
                })
                .to_string()
                .into(),
            ),
    );
    assert_eq!(invalid.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[test]
fn huge_3d_box_fill_refuses_before_allocating_while_sparse_far_cells_succeed() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let created = EditorHost::new().dispatch(&mut session, new_tile_data());
    assert!(created.is_success(), "{created:?}");
    let bytes: String = serde_json::from_str(created.value.unwrap().as_str().unwrap()).unwrap();

    let huge_fill = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
            .with_argument("dimension", "3d".into())
            .with_argument(
                "request",
                serde_json::json!({
                    "bytes": bytes,
                    "operation": {
                        "kind": "fill",
                        "position": [0, 0, 0],
                        "size": [100_000, 1, 100_000],
                        "tile": 1,
                        "orientation": 0
                    }
                })
                .to_string()
                .into(),
            ),
    );
    let error = huge_fill.error.expect("huge 3D box fill must be refused");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(
        error.message.contains("4194304"),
        "unexpected message: {}",
        error.message
    );

    // Sparse chunked storage handles far-apart individual cells cheaply.
    let sparse = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
            .with_argument("dimension", "3d".into())
            .with_argument(
                "request",
                serde_json::json!({
                    "bytes": bytes,
                    "operation": {
                        "kind": "setBatch",
                        "edits": [[0, 0, 0, 1, 0], [100_000, 0, 100_000, 1, 0]]
                    }
                })
                .to_string()
                .into(),
            ),
    );
    assert!(sparse.is_success(), "{sparse:?}");
    let sparse_bytes: String = serde_json::from_str(sparse.value.unwrap().as_str().unwrap()).unwrap();
    let count = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
            .with_argument("dimension", "3d".into())
            .with_argument(
                "request",
                serde_json::json!({"bytes": sparse_bytes, "operation": {"kind": "count"}})
                    .to_string()
                    .into(),
            ),
    );
    assert_eq!(count.value.unwrap().as_str().unwrap(), "2");
}

#[test]
fn auto_tile_3d_tileset_metadata_solve_and_erase_use_runtime_solver() {
    use acacia_asset::{
        AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
        ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
    };
    use acacia_core::AssetId;
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mesh = AssetId::new();
    let material = AssetId::new();
    let source = format!(
        r#"type = "acacia.tilemap.tileset3d"
[[auto_tile_sets]]
name = "Walls"
mode = "sides"
[auto_tile_sets.transforms]
rotate = true
prefer_untransformed = true
[[auto_tile_sets.terrains]]
name = "Wall"
color = [0.4, 0.6, 0.9, 1.0]

[[tiles]]
id = 0
name = "Solo"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [-1, -1, -1, -1, -1, -1, -1, -1]

[[tiles]]
id = 1
name = "Endcap"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [0, -1, -1, -1, -1, -1, -1, -1]
"#
    );
    let stored: acacia_tilemap3d::StoredTileset3D = toml::from_str(&source).unwrap();
    let encoded = encode_aval(&stored);

    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(&project).unwrap();
    let tileset_id = write
        .registry_mut()
        .register_authored_source("assets/walls3d.acaciadata", "acacia.tilemap.tileset3d")
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{tileset_id}.bin"));
    std::fs::write(&staged, &encoded).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            tileset_id,
            AssetKey::project("assets/walls3d.acaciadata").unwrap(),
            hash_bytes(&encoded),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test-tileset3d",
            "1",
            "1",
            "acacia-tilemap3d-editor-tests",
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
                asset_id: tileset_id,
                subasset: None,
                type_name: "acacia.tilemap.tileset3d".to_owned(),
                object_sha256: object,
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    let session = EditorSession::new();
    let mut snapshot = session.snapshot();
    snapshot.project_path = project.to_string_lossy().into_owned();
    let meta_resp = EditorHost::new().answer_query(
        &snapshot,
        route_spec(shared_api::EDITOR_SESSION_TILESET_GET_TILES).unwrap().route,
        &EditorHostRequest::new(shared_api::EDITOR_SESSION_TILESET_GET_TILES)
            .with_argument("dimension", "3d".into())
            .with_argument("id", tileset_id.to_string().into()),
    );
    assert!(meta_resp.is_success(), "{meta_resp:?}");
    let meta: serde_json::Value = serde_json::from_str(meta_resp.value.unwrap().as_str().unwrap()).unwrap();
    assert_eq!(meta["autoTileSets"][0]["name"], serde_json::json!("Walls"));
    assert_eq!(
        meta["tiles"][0]["autoTile"],
        serde_json::json!({"set": 0, "terrain": 0})
    );

    let query = |payload: serde_json::Value| {
        EditorHost::new().answer_query(
            &snapshot,
            route_spec(shared_api::EDITOR_SESSION_TILE_DATA_QUERY).unwrap().route,
            &EditorHostRequest::new(shared_api::EDITOR_SESSION_TILE_DATA_QUERY)
                .with_argument("dimension", "3d".into())
                .with_argument("request", payload.to_string().into()),
        )
    };
    let empty_bytes: String = serde_json::from_str(
        query(serde_json::json!({"bytes": null, "operation": {"kind": "new"}}))
            .value
            .unwrap()
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let painted = query(serde_json::json!({
        "bytes": empty_bytes,
        "operation": {
            "kind": "autoTileSet",
            "tileset": tileset_id.to_string(),
            "seed": 5,
            "set": 0,
            "terrain": 0,
            "cells": [[0, 0, 0], [1, 0, 0]],
            "cellLayout": "Square",
            "staggerAxis": "Y",
            "staggerIndex": "Odd"
        }
    }));
    assert!(painted.is_success(), "{painted:?}");
    let painted_bytes: String = serde_json::from_str(painted.value.unwrap().as_str().unwrap()).unwrap();
    let data = acacia_tilemap3d::engine::tile_data_3d_from_bytes(&BASE64.decode(&painted_bytes).unwrap()).unwrap();
    assert_eq!(data.get_tile(Vector3Int::new(0, 0, 0)).tile_id(), Some(1));
    assert_eq!(data.get_tile(Vector3Int::new(0, 0, 0)).orientation().index(), 0);
    assert_eq!(data.get_tile(Vector3Int::new(1, 0, 0)).tile_id(), Some(1));
    assert_eq!(data.get_tile(Vector3Int::new(1, 0, 0)).orientation().index(), 2);

    let erased = query(serde_json::json!({
        "bytes": painted_bytes,
        "operation": {
            "kind": "autoTileErase",
            "tileset": tileset_id.to_string(),
            "seed": 5,
            "set": 0,
            "cells": [[1, 0, 0]],
            "cellLayout": "Square",
            "staggerAxis": "Y",
            "staggerIndex": "Odd"
        }
    }));
    assert!(erased.is_success(), "{erased:?}");
    let erased_bytes: String = serde_json::from_str(erased.value.unwrap().as_str().unwrap()).unwrap();
    let data_after = acacia_tilemap3d::engine::tile_data_3d_from_bytes(&BASE64.decode(&erased_bytes).unwrap()).unwrap();
    assert_eq!(data_after.get_tile(Vector3Int::new(0, 0, 0)).tile_id(), Some(0));
    assert!(data_after.get_tile(Vector3Int::new(1, 0, 0)).is_empty());
}
