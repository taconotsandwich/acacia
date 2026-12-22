use std::cell::RefCell;

use super::{dispatch, dispatch_live, query};
use crate::routes::{ROUTES, api};
use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::{EditorJobId, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostValue,
    routes::{HostRoute, PackageRoute, RouteBinding, route_spec},
};

/// Live services whose managed brush answers or fails as told, recording the
/// tool queries, frames and events the routes ask for.
struct Editor {
    answer: Result<EditorHostValue, String>,
    queries: RefCell<Vec<(String, String)>>,
    frames: RefCell<u32>,
    events: RefCell<Vec<String>>,
}

impl Editor {
    fn new(answer: Result<EditorHostValue, String>) -> Self {
        Self {
            answer,
            queries: RefCell::new(Vec::new()),
            frames: RefCell::new(0),
            events: RefCell::new(Vec::new()),
        }
    }
}

impl LiveRouteServices for Editor {
    fn start_nav_mesh_bake(&self, _bake: NavBakeRequest) -> Option<EditorJobId> {
        None
    }

    fn managed_tool_query(
        &self,
        callback: &str,
        request: &EditorHostRequest,
    ) -> Result<EditorHostValue, acacia_editor::host::package_routes::ManagedToolQueryError> {
        self.queries
            .borrow_mut()
            .push((callback.to_owned(), request.api.clone()));
        self.answer
            .clone()
            .map_err(acacia_editor::host::package_routes::ManagedToolQueryError::QueryReplyMessage)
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
    let RouteBinding::Host(HostRoute::Package(route)) = route_spec(api).unwrap().binding else {
        panic!("{api} must be a package route");
    };
    route
}

fn new_tile_data() -> EditorHostRequest {
    EditorHostRequest::new(api::EDITOR_SESSION_TILE_DATA3D_QUERY).with_argument(
        "request",
        EditorHostValue::String(r#"{"operation":{"kind":"new"}}"#.into()),
    )
}

#[test]
fn every_route_is_registered_as_a_tilemap3d_package_route() {
    crate::initialize_editor_registry();
    for spec in ROUTES {
        assert_eq!(route(spec.api).package, "acacia-tilemap3d", "{}", spec.api);
    }
}

#[test]
fn the_brush_answers_through_the_managed_tool_and_redraws_after_an_edit() {
    crate::initialize_editor_registry();
    let editor = Editor::new(Ok(EditorHostValue::Bool(true)));
    for api in [
        api::EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE,
        api::EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE,
    ] {
        let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
        assert_eq!(response.value, Some(EditorHostValue::Bool(true)));
    }
    assert_eq!(
        *editor.queries.borrow(),
        [
            api::EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE,
            api::EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE
        ]
        .map(|api| ("InvokeTilemap3DBrush".to_owned(), api.to_owned()))
    );
    assert_eq!(*editor.frames.borrow(), 1, "only the edit redraws");
    assert!(editor.events.borrow().is_empty());
}

#[test]
fn a_refused_brush_edit_is_a_state_error_and_draws_nothing() {
    crate::initialize_editor_registry();
    let editor = Editor::new(Err("tile -2".into()));
    let api = api::EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE;
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "tile -2");
    assert_eq!(*editor.frames.borrow(), 0);
}

#[test]
fn a_brush_change_raises_its_event_and_redraws_without_asking_the_tool() {
    crate::initialize_editor_registry();
    let editor = Editor::new(Err("unused".into()));
    let api = api::EDITOR_SESSION_TILEMAP3D_BRUSH_CHANGED;
    let response = dispatch_live(&editor, route(api), &EditorHostRequest::new(api)).unwrap();
    assert!(response.is_success(), "{response:?}");
    assert_eq!(*editor.events.borrow(), ["tilemap3dBrushChanged"]);
    assert_eq!(*editor.frames.borrow(), 1);
    assert!(editor.queries.borrow().is_empty());
}

#[test]
fn tile_data_answers_from_the_request_in_any_session() {
    crate::initialize_editor_registry();
    let editor = Editor::new(Err("unused".into()));
    let tile_data = route(api::EDITOR_SESSION_TILE_DATA3D_QUERY);
    assert!(dispatch_live(&editor, tile_data, &new_tile_data()).is_none());
    let mut session = EditorSession::new();
    let answered = dispatch(&mut session, tile_data, &new_tile_data());
    assert!(answered.is_success(), "{answered:?}");
    assert_eq!(query(&session.snapshot(), tile_data, &new_tile_data()), Some(answered));
}

#[test]
fn the_tileset_query_reports_a_missing_project_through_the_host() {
    crate::initialize_editor_registry();
    let id = acacia_core::AssetId::NIL.to_string();
    let request = EditorHostRequest::new(api::EDITOR_SESSION_TILESET3D_GET_TILES).with_argument("id", id.into());
    let response = acacia_editor::host::EditorHost::new().dispatch(&mut EditorSession::new(), request);
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert_eq!(error.message, "No project is open");
}

#[test]
fn a_tile_data_path_needs_a_saved_world_and_the_session() {
    crate::initialize_editor_registry();
    let editor = Editor::new(Err("unused".into()));
    let api = api::EDITOR_SESSION_TILEMAP3D_RESOLVE_TILE_DATA_PATH;
    let request = EditorHostRequest::new(api).with_argument("stem", "tiles".into());
    assert!(dispatch_live(&editor, route(api), &request).is_none());
    let mut session = EditorSession::new();
    assert_eq!(query(&session.snapshot(), route(api), &request), None);
    let response = dispatch(&mut session, route(api), &request);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::State);
    let missing = dispatch(&mut session, route(api), &EditorHostRequest::new(api));
    assert_eq!(missing.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[test]
fn a_bare_session_has_no_brush() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let api = api::EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE;
    let response = dispatch(&mut session, route(api), &EditorHostRequest::new(api));
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::State);
    assert_eq!(
        query(&session.snapshot(), route(api), &EditorHostRequest::new(api)),
        None
    );
}
