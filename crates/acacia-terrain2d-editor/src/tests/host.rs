use std::cell::RefCell;

use super::{dispatch, dispatch_live, query};
use crate::routes::{ROUTES, api};
use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::{EditorJobId, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{PackageRoute, Route, route_spec},
};

/// Live services whose managed route host answers or fails as told, recording
/// the managed routes, frames and events the routes ask for.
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
}

fn route(api: &str) -> PackageRoute {
    let Route::Package(route) = route_spec(api).unwrap().route else {
        panic!("{api} must be a package route");
    };
    route
}

fn outline_request() -> EditorHostRequest {
    EditorHostRequest::new(api::EDITOR_SESSION_TERRAIN2D_COMPUTE_OUTLINE)
        .with_argument("points", EditorHostValue::from_json(serde_json::json!([])))
        .with_argument("closed", EditorHostValue::from_json(serde_json::json!(true)))
        .with_argument("detail", EditorHostValue::from_json(serde_json::json!(16)))
}

#[test]
fn every_route_is_registered_as_a_terrain2d_package_route() {
    crate::initialize_editor_registry();
    for spec in ROUTES {
        assert_eq!(route(spec.api).package, "acacia-terrain2d", "{}", spec.api);
    }
}

#[test]
fn the_shape_tool_answers_through_managed_routes_and_redraws_after_an_edit() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::success(Some(EditorHostValue::Bool(true))));
    for api in [
        api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE,
        api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
    ] {
        let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
        assert_eq!(response.value, Some(EditorHostValue::Bool(true)));
    }
    assert_eq!(
        *editor.routes.borrow(),
        [
            api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE.to_owned(),
            api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT.to_owned(),
        ]
    );
    assert_eq!(*editor.frames.borrow(), 1, "only the edit redraws");
    assert!(editor.events.borrow().is_empty());
}

#[test]
fn a_refused_edit_or_unloaded_handler_is_a_state_error_and_draws_nothing() {
    crate::initialize_editor_registry();
    let api = api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT;

    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "no point 4"));
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "no point 4");
    assert_eq!(*editor.frames.borrow(), 0);

    let missing = Editor::new(EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        "nested capability unavailable",
    ));
    let response = dispatch_live(&missing, route(api), &EditorHostRequest::new(api)).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("Terrain2D shape tool"), "{}", error.message);
    assert!(
        error.message.contains("nested capability unavailable"),
        "{}",
        error.message
    );
    assert!(!error.message.to_ascii_lowercase().contains("unknown route"));
    assert_eq!(*missing.frames.borrow(), 0);
}

#[test]
fn a_selection_change_raises_its_event_without_asking_the_tool() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let api = api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED;
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    assert!(response.is_success(), "{response:?}");
    assert_eq!(*editor.events.borrow(), ["terrain2dPointSelectionChanged"]);
    assert!(editor.routes.borrow().is_empty());
}

#[test]
fn outline_queries_answer_from_the_request_in_any_session() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let outline = route(api::EDITOR_SESSION_TERRAIN2D_COMPUTE_OUTLINE);
    assert!(dispatch_live(&editor, outline, &outline_request()).is_none());
    let mut session = EditorSession::new();
    let answered = dispatch(&mut session, outline, &outline_request());
    assert!(answered.is_success(), "{answered:?}");
    let snapshot = session.snapshot();
    assert_eq!(query(&snapshot, outline, &outline_request()), Some(answered));
}

#[test]
fn spline_queries_answer_from_the_request_in_any_session() {
    crate::initialize_editor_registry();
    let editor = Editor::new(EditorHostResponse::error(EditorHostErrorKind::State, "unused"));
    let api = api::EDITOR_SESSION_SPLINE2D_LENGTH;
    let points = serde_json::json!([
        {"position": [0.0, 0.0], "in_tangent": [0.0, 0.0], "out_tangent": [0.0, 0.0], "mode": "Linear"},
        {"position": [3.0, 4.0], "in_tangent": [0.0, 0.0], "out_tangent": [0.0, 0.0], "mode": "Linear"},
    ]);
    let request = EditorHostRequest::new(api)
        .with_argument("points", EditorHostValue::from_json(points))
        .with_argument("closed", EditorHostValue::from_json(serde_json::json!(false)));
    assert!(dispatch_live(&editor, route(api), &request).is_none());
    let mut session = EditorSession::new();
    let answered = dispatch(&mut session, route(api), &request);
    assert!(answered.is_success(), "{answered:?}");
    let length: f64 = serde_json::from_value(serde_json::to_value(answered.value.clone().unwrap()).unwrap()).unwrap();
    assert!((length - 5.0).abs() < 1e-4, "{length}");
    assert_eq!(query(&session.snapshot(), route(api), &request), Some(answered));
}

#[test]
fn a_bare_session_has_no_shape_tool() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let api = api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE;
    let response = dispatch(&mut session, route(api), &EditorHostRequest::new(api));
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::State);
    assert_eq!(
        query(&session.snapshot(), route(api), &EditorHostRequest::new(api)),
        None
    );
}
