use std::collections::BTreeSet;

use acacia_editor::recent::LauncherService;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::routes::{api, RouteSpec, ROUTE_GROUPS};
use acacia_editor_protocol::EditorHostValue;

use super::*;

/// Host-bound `Query` routes in the registry. The literal is pinned by
/// `acacia-editor-protocol/tests/route_kinds.rs`; it is repeated here so a
/// route that changes kind fails with a routing message, not just a count.
const HOST_QUERY_ROUTES: usize = 51;
/// Host-bound routes that mutate: every `Command` plus every `CommandValue`.
const HOST_MUTATING_ROUTES: usize = 102;

/// The query routes that still run against the editor session because they read
/// a live service no snapshot can carry: a running play session, the launcher's
/// on-disk recents, the project import catalog, package refresh recovery, the
/// graph authoring session, a bake or a compile, or the expanded node graph
/// behind a component reference field.
///
/// Shrinking this list is the point of the refactor; growing it is a
/// regression. Either way the set is asserted whole, so it cannot drift
/// silently.
const SESSION_BOUND_QUERIES: [&str; 10] = [
    api::ASSETS_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS,
    api::AUTHORING_GRAPH_SNAPSHOT,
    api::AUTHORING_LIGHTING_BAKE_PROBES,
    api::AUTHORING_NAVIGATION_BAKE,
    api::AUTHORING_SHADER_GRAPH_COMPILE,
    api::EDITOR_APPLICATION_PLAY_STATE_SNAPSHOT,
    api::INSPECTION_INSPECTOR_GET_VALUE,
    api::LAUNCHER_LAUNCHER_RECENT_PROJECTS,
    api::LAUNCHER_LAUNCHER_VALIDATE_PROJECT_PATH,
    api::PACKAGES_ENGINE_PACKAGES_GET_PACKAGES,
];

const SNAPSHOT_BOUND_QUERIES: usize = HOST_QUERY_ROUTES - SESSION_BOUND_QUERIES.len();

fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    EditorSession::default().with_launcher(LauncherService::with_recents_path(
        temp.path().join("recent-projects.toml"),
    ))
}

fn host_bound_specs() -> impl Iterator<Item = &'static RouteSpec> {
    ROUTE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .filter(|spec| spec.binding.host().is_some())
}

fn is_session_bound(api: &str) -> bool {
    SESSION_BOUND_QUERIES.contains(&api)
}

/// A request that satisfies `validate_argument_shape` for `spec`: every
/// required argument present and nothing else. The values are placeholders, so
/// most routes answer "not found" -- an answer both paths still owe identically.
fn request_for(spec: &RouteSpec) -> EditorHostRequest {
    let mut request = EditorHostRequest::new(spec.api);
    for argument in spec.arguments.iter().filter(|argument| argument.required) {
        let value = if spec.api == api::HEADLESS_DESCRIBE_ROUTE {
            EditorHostValue::String(api::HEADLESS_SNAPSHOT.to_string())
        } else {
            EditorHostValue::String(String::new())
        };
        request = request.with_argument(argument.name, value);
    }
    request
}

fn locked_flag(response: &EditorHostResponse) -> Option<bool> {
    let EditorHostValue::Object(fields) = response.value.as_ref()? else {
        return None;
    };
    match fields.get("locked")? {
        EditorHostValue::Bool(locked) => Some(*locked),
        _ => None,
    }
}

/// The routing table itself: walking `ROUTE_GROUPS`, every host-bound query
/// route but the ten listed above is answered from the snapshot, and no
/// mutating route is.
///
/// The mutating half is checked twice. `SnapshotQueryRouter::dispatch` refuses
/// them on their declared `RouteKind`, and `EditorHost::answer_query` -- the
/// session-free fan-out behind it -- has no arm for them either. The second
/// check is the load-bearing one: it proves the snapshot path cannot reach a
/// mutating handler even when the kind guard is bypassed.
#[test]
fn query_routes_answer_from_the_snapshot_and_mutating_routes_do_not() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session = isolated_session(&temp);
    let router = SnapshotQueryRouter::new(session.snapshot_handle());
    let published = router.snapshots().read();

    let mut answered_from_snapshot = 0;
    let mut left_to_the_session = BTreeSet::new();
    let mut mutating = 0;
    for spec in host_bound_specs() {
        let route = spec.binding.host().expect("host-bound route");
        let request = request_for(spec);
        let routed = router.dispatch(&request).is_some();
        let fanned_out = EditorHost
            .answer_query(&published.snapshot, route, &request)
            .is_some();
        match spec.kind {
            RouteKind::Query if routed => {
                assert!(
                    fanned_out,
                    "query route '{}' is routed to the snapshot but has no snapshot answer",
                    spec.api
                );
                answered_from_snapshot += 1;
            }
            RouteKind::Query => {
                left_to_the_session.insert(spec.api);
            }
            RouteKind::Command | RouteKind::CommandValue => {
                assert!(
                    !routed,
                    "mutating route '{}' was answered from the snapshot",
                    spec.api
                );
                assert!(
                    !fanned_out,
                    "mutating route '{}' has a snapshot answer",
                    spec.api
                );
                mutating += 1;
            }
        }
    }

    assert_eq!(
        left_to_the_session,
        SESSION_BOUND_QUERIES
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        "the set of query routes still running against the session moved"
    );
    assert_eq!(
        answered_from_snapshot, SNAPSHOT_BOUND_QUERIES,
        "snapshot-answered query route count moved"
    );
    assert_eq!(
        answered_from_snapshot + left_to_the_session.len(),
        HOST_QUERY_ROUTES,
        "host-bound query route count moved"
    );
    assert_eq!(
        mutating, HOST_MUTATING_ROUTES,
        "host-bound mutating route count moved"
    );
}

/// Every query the snapshot answers must answer exactly what the session
/// answers for the same request, so moving a route onto the snapshot path is
/// invisible to callers.
#[test]
fn every_snapshot_answer_matches_the_session_answer() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut session = isolated_session(&temp);
    let host = EditorHost;

    // Move the session off its defaults first. The session-owned fields the
    // snapshot now carries only prove anything once they disagree with the
    // values `EditorState::snapshot` seeds them with.
    let locked = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD),
    );
    assert!(locked.error.is_none(), "lock script reload: {locked:?}");
    let collapsed = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::DIAGNOSTICS_EDITOR_CONSOLE_SET_COLLAPSE_ENABLED)
            .with_argument("enabled", EditorHostValue::Bool(true)),
    );
    assert!(collapsed.error.is_none(), "collapse console: {collapsed:?}");

    let router = SnapshotQueryRouter::new(session.snapshot_handle());
    let mut compared = 0;
    for spec in host_bound_specs().filter(|spec| spec.kind == RouteKind::Query) {
        if is_session_bound(spec.api) {
            continue;
        }
        let request = request_for(spec);
        let from_snapshot = router.dispatch(&request).unwrap_or_else(|| {
            panic!(
                "query route '{}' was not answered from the snapshot",
                spec.api
            )
        });
        let from_session = host.dispatch_spec_through_session(&mut session, spec, &request);
        assert_eq!(
            from_snapshot, from_session,
            "query route '{}' answers differently through the snapshot",
            spec.api
        );
        compared += 1;
    }

    assert_eq!(
        compared, SNAPSHOT_BOUND_QUERIES,
        "the differential did not cover every snapshot-answered query"
    );
}

/// Ordering: a command runs against the session, and the very next query --
/// served from the handle, never from the session -- already reflects it.
#[test]
fn a_query_after_a_command_observes_the_command() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut session = isolated_session(&temp);
    let host = EditorHost;
    let router = SnapshotQueryRouter::new(session.snapshot_handle());
    let reload_state = EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE);

    let before = router
        .dispatch(&reload_state)
        .expect("script reload state is answered from the snapshot");
    assert_eq!(locked_flag(&before), Some(false));
    let version_before = router.version();

    let locked = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD),
    );
    assert!(locked.error.is_none(), "lock script reload: {locked:?}");

    assert!(
        router.version() > version_before,
        "a mutating route must publish a new snapshot"
    );
    let after = router
        .dispatch(&reload_state)
        .expect("script reload state is answered from the snapshot");
    assert_eq!(
        locked_flag(&after),
        Some(true),
        "the query did not observe the command that preceded it"
    );
    assert_ne!(before, after);
}
