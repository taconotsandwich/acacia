use std::cell::RefCell;

use super::dispatch_live;
use crate::routes::api;
use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::session::EditorJobId;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostValue,
    routes::{HostRoute, RouteBinding, route_spec},
};

/// Host services that record the bakes they are asked for and hand out job
/// ids, or none once their background work is shut down.
struct Bakes {
    running: bool,
    started: RefCell<Vec<NavBakeRequest>>,
}

impl Bakes {
    fn new(running: bool) -> Self {
        Self {
            running,
            started: RefCell::new(Vec::new()),
        }
    }
}

impl LiveRouteServices for Bakes {
    fn start_nav_mesh_bake(&self, bake: NavBakeRequest) -> Option<EditorJobId> {
        self.started.borrow_mut().push(bake);
        self.running.then(|| EditorJobId::from_u64(7))
    }

    fn managed_tool_query(
        &self,
        callback: &str,
        _request: &EditorHostRequest,
    ) -> Result<EditorHostValue, acacia_editor::host::package_routes::ManagedToolQueryError> {
        Err(
            acacia_editor::host::package_routes::ManagedToolQueryError::QueryReplyMessage(format!(
                "no managed tool answers {callback}"
            )),
        )
    }

    fn request_viewport_frame(&self) {}

    fn raise_event(&self, _kind: &str) -> bool {
        false
    }
}

fn floats(values: &[f64]) -> EditorHostValue {
    EditorHostValue::List(values.iter().copied().map(EditorHostValue::F64).collect())
}

fn bake_request() -> EditorHostRequest {
    EditorHostRequest::new(api::EDITOR_SESSION_NAVIGATION_BAKE)
        .with_argument("vertices", floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]))
        .with_argument(
            "indices",
            EditorHostValue::List([0_u64, 2, 1].map(EditorHostValue::U64).to_vec()),
        )
        .with_argument("agentRadius", EditorHostValue::F64(0.25))
}

fn route() -> acacia_editor_protocol::routes::PackageRoute {
    let RouteBinding::Host(HostRoute::Package(route)) =
        route_spec(api::EDITOR_SESSION_NAVIGATION_BAKE).unwrap().binding
    else {
        panic!("navigation bake must be a package route");
    };
    route
}

#[test]
fn a_running_editor_bakes_as_a_job_and_answers_with_its_id() {
    crate::initialize_editor_registry();
    let bakes = Bakes::new(true);
    let response = dispatch_live(&bakes, route(), &bake_request()).unwrap();
    assert!(response.is_success(), "{response:?}");
    let Some(EditorHostValue::Object(value)) = response.value else {
        panic!("a job route must answer with an object");
    };
    assert_eq!(value.get("jobId"), Some(&7_u64.into()));
    assert_eq!(value.get("message"), Some(&"Baking a navmesh.".into()));

    let started = bakes.started.borrow();
    let [bake] = started.as_slice() else {
        panic!("one bake must start");
    };
    assert_eq!(bake.vertices.len(), 9);
    assert_eq!(bake.indices, [0, 2, 1]);
    assert_eq!(bake.params.agent_radius, Some(0.25));
}

#[test]
fn malformed_geometry_starts_no_bake() {
    crate::initialize_editor_registry();
    let bakes = Bakes::new(true);
    let request = EditorHostRequest::new(api::EDITOR_SESSION_NAVIGATION_BAKE).with_argument("vertices", floats(&[0.0]));
    let response = dispatch_live(&bakes, route(), &request).unwrap();
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    assert!(bakes.started.borrow().is_empty());
}

#[test]
fn a_shut_down_editor_refuses_the_bake() {
    crate::initialize_editor_registry();
    let response = dispatch_live(&Bakes::new(false), route(), &bake_request()).unwrap();
    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "Background work is shut down.");
}
