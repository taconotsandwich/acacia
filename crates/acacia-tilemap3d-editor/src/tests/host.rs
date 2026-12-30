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
