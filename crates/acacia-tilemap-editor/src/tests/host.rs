use std::cell::RefCell;

use super::{TilemapDimensionHandler, dispatch, dispatch_live, query};
use crate::dimension::TilemapDimension;
use crate::routes::{ROUTES, api};
use acacia_asset::FailedLoad;
use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::{EditorJobId, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{PackageRoute, Route, route_spec},
};

fn fake_query(
    project_path: &str,
    services: Option<&dyn LiveRouteServices>,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let payload = request
        .arguments
        .get("request")
        .and_then(EditorHostValue::as_str)
        .unwrap_or_default();
    let mode = if services.is_some() { "live" } else { "bare" };
    EditorHostResponse::success(Some(format!("d2:{mode}:{project_path}:{payload}").into()))
}

fn fake_tileset(
    project_path: &str,
    _request: &EditorHostRequest,
    _report_failed_load: &mut dyn FnMut(FailedLoad),
) -> EditorHostResponse {
    if project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::Asset, "No project is open");
    }
    EditorHostResponse::success(Some(r#"{"tiles":[]}"#.into()))
}

const TEST_D2_HANDLER: TilemapDimensionHandler = TilemapDimensionHandler {
    dimension: TilemapDimension::D2,
    component_key: "acacia.render2d.Tilemap2D",
    tile_data_extension: "tile-data",
    query_tile_data: fake_query,
    tileset_tiles: fake_tileset,
};

pub(crate) fn register_test_handlers(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TEST_D2_HANDLER);
}

struct Editor {
    answer: EditorHostResponse,
    routes: RefCell<Vec<String>>,
    frames: RefCell<u32>,
    events: RefCell<Vec<String>>,
}

impl Editor {
    fn new(answer: EditorHostResponse) -> Self {
        Self {
            answer,
            routes: RefCell::new(Vec::new()),
            frames: RefCell::new(0),
            events: RefCell::new(Vec::new()),
        }
    }
}

impl LiveRouteServices for Editor {
    fn start_nav_mesh_bake(&self, _bake: NavBakeRequest) -> Option<EditorJobId> {
        None
    }

    fn dispatch_managed_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        self.routes.borrow_mut().push(request.api.clone());
        self.answer.clone()
    }

    fn request_viewport_frame(&self) {
        *self.frames.borrow_mut() += 1;
    }

    fn raise_event(&self, kind: &str) -> bool {
        self.events.borrow_mut().push(kind.to_owned());
        true
    }

    fn project_path(&self) -> Option<String> {
        Some("/live-project".into())
    }
}

fn route(api: &str) -> PackageRoute {
    let Route::Package(route) = route_spec(api).unwrap().route else {
        panic!("{api} must be a package route");
    };
    route
}

#[test]
fn every_route_is_registered_under_shared_tilemap_editor_package() {
    crate::initialize_editor_registry();
    for spec in ROUTES {
        assert_eq!(route(spec.api).package, "acacia-tilemap-editor", "{}", spec.api);
        assert_eq!(spec.compiled_with(), vec!["acacia-tilemap", "acacia-tilemap3d"]);
    }
}

#[test]
fn brush_routes_reach_managed_routes_and_redraw_after_set() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::success(Some(EditorHostValue::Bool(true))));
    for api in [
        api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE,
        api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE,
    ] {
        let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
        assert_eq!(response.value, Some(EditorHostValue::Bool(true)));
    }
    assert_eq!(
        *editor.routes.borrow(),
        [
            api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE.to_owned(),
            api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE.to_owned(),
        ]
    );
    assert_eq!(*editor.frames.borrow(), 1);
    assert!(editor.events.borrow().is_empty());
}

#[test]
fn a_refused_brush_edit_or_unloaded_handler_is_a_state_error_and_draws_nothing() {
    crate::initialize_editor_registry();
    let api = api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE;

    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "tile -2"));
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "tile -2");
    assert_eq!(*editor.frames.borrow(), 0);

    let missing = Editor::new(EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        "nested capability unavailable",
    ));
    let response = dispatch_live(&missing, route(api), &EditorHostRequest::new(api)).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("tilemap brush"), "{}", error.message);
    assert!(
        error.message.contains("nested capability unavailable"),
        "{}",
        error.message
    );
    assert!(!error.message.to_ascii_lowercase().contains("unknown route"));
    assert_eq!(*missing.frames.borrow(), 0);
}

#[test]
fn brush_change_raises_shared_event_and_redraws() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let api = api::EDITOR_SESSION_TILEMAP_BRUSH_CHANGED;
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    assert!(response.is_success(), "{response:?}");
    assert_eq!(*editor.events.borrow(), ["tilemapBrushChanged"]);
    assert_eq!(*editor.frames.borrow(), 1);
}

#[test]
fn tile_data_and_tileset_routes_dispatch_by_dimension_and_reject_unregistered_or_bad_dimension() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let data_route = route(api::EDITOR_SESSION_TILE_DATA_QUERY);

    let d2_request = EditorHostRequest::new(api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "2d".into())
        .with_argument("request", "ping".into());
    let answered = dispatch(&mut session, data_route, &d2_request);
    assert_eq!(answered.value, Some("d2:bare::ping".into()));
    assert_eq!(query(&session.snapshot(), data_route, &d2_request), Some(answered));

    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let live_answered = dispatch_live(&editor, data_route, &d2_request).unwrap();
    assert_eq!(live_answered.value, Some("d2:live:/live-project:ping".into()));

    let d3_request = EditorHostRequest::new(api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "3d".into())
        .with_argument("request", "ping".into());
    let missing_handler = dispatch(&mut session, data_route, &d3_request);
    assert_eq!(missing_handler.error.unwrap().kind, EditorHostErrorKind::State);

    let bad_dimension = EditorHostRequest::new(api::EDITOR_SESSION_TILE_DATA_QUERY)
        .with_argument("dimension", "4d".into())
        .with_argument("request", "ping".into());
    let invalid = dispatch(&mut session, data_route, &bad_dimension);
    assert_eq!(invalid.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);

    let tileset_request = EditorHostRequest::new(api::EDITOR_SESSION_TILESET_GET_TILES)
        .with_argument("dimension", "2d".into())
        .with_argument("id", acacia_core::AssetId::NIL.to_string().into());
    let response = acacia_editor::host::EditorHost::new().dispatch(&mut session, tileset_request);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::Asset);
}

#[test]
fn resolve_tile_data_path_and_brush_state_require_session_and_live_editor() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let path_api = api::EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH;
    let path_request = EditorHostRequest::new(path_api)
        .with_argument("dimension", "2d".into())
        .with_argument("stem", "tiles".into());
    assert_eq!(query(&session.snapshot(), route(path_api), &path_request), None);
    let response = dispatch(&mut session, route(path_api), &path_request);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::State);

    let brush_api = api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE;
    let bare = dispatch(&mut session, route(brush_api), &EditorHostRequest::new(brush_api));
    assert_eq!(bare.error.unwrap().kind, EditorHostErrorKind::State);
    assert_eq!(
        query(
            &session.snapshot(),
            route(brush_api),
            &EditorHostRequest::new(brush_api)
        ),
        None
    );
}
