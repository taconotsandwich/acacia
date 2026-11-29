use acacia_editor::recent::LauncherService;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostValue;
use acacia_editor_protocol::routes::{ROUTE_GROUPS, RouteSpec, api};

use super::*;

/// Host-bound `Query` routes in the registry this crate links. This crate
/// links no package editor crate, so the routes those register are not
/// counted; acacia-acceptance's `route_registry` pins the counts with every
/// package's routes. The literal is repeated here so a route that changes kind
/// fails with a routing message, not just a count.
const HOST_QUERY_ROUTES: usize = 46;
/// Host-bound routes that mutate: every `Command` plus every `CommandValue`.
const HOST_MUTATING_ROUTES: usize = 99;

fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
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
/// route is answered from the snapshot, and no mutating route is.
///
/// The mutating half is checked twice. `SnapshotQueryRouter::dispatch` refuses
/// them on their declared `RouteKind`, and `EditorHost::answer_query` -- the
/// session-free fan-out behind it -- falls through to
/// [`EditorHost::missing_route`] rather than running a handler. The second check
/// is the load-bearing one: it proves the snapshot path cannot reach a mutating
/// handler even when the kind guard is bypassed. A query route fails it if the
/// fan-out has no arm for it; an engine package this build excludes answers with
/// its own message, which is a handler, not the fall-through.
#[test]
fn query_routes_answer_from_the_snapshot_and_mutating_routes_do_not() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session = isolated_session(&temp);
    let router = SnapshotQueryRouter::new(session.snapshot_handle());
    let published = router.snapshots().read();

    let mut answered_from_snapshot = 0;
    let mut mutating = 0;
    for spec in host_bound_specs() {
        let route = spec.binding.host().expect("host-bound route");
        let request = request_for(spec);
        let routed = router.dispatch(&request).is_some();
        let fanned_out = EditorHost.answer_query(&published.snapshot, route, &request);
        let unhandled = fanned_out == EditorHost::missing_route(spec.api);
        match spec.kind {
            RouteKind::Query => {
                assert!(
                    routed,
                    "query route '{}' is not answered from the snapshot",
                    spec.api
                );
                assert!(
                    !unhandled,
                    "query route '{}' has no snapshot answer",
                    spec.api
                );
                answered_from_snapshot += 1;
            }
            RouteKind::Command | RouteKind::CommandValue | RouteKind::Job => {
                assert!(
                    !routed,
                    "mutating route '{}' was answered from the snapshot",
                    spec.api
                );
                assert!(
                    unhandled,
                    "mutating route '{}' has a snapshot answer",
                    spec.api
                );
                mutating += 1;
            }
        }
    }

    assert_eq!(
        answered_from_snapshot, HOST_QUERY_ROUTES,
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
        compared, HOST_QUERY_ROUTES,
        "the differential did not cover every query route"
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
