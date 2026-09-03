use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::ThreadId;
use std::time::Duration;

use acacia_editor::recent::LauncherService;
use acacia_editor_protocol::routes::{api, RouteKind, RouteSpec, ROUTE_GROUPS};
use acacia_editor_protocol::EditorHostValue;

use super::*;

/// Host-bound `Query` routes in the registry, and host-bound routes that mutate.
/// Both literals are pinned by `acacia-editor-protocol/tests/route_kinds.rs` and
/// repeated in the snapshot-query tests; repeating them again here means a route
/// that changes kind fails with a routing message rather than a silent gap in
/// the round trip below.
const HOST_QUERY_ROUTES: usize = 50;
const HOST_MUTATING_ROUTES: usize = 103;

/// How long a test waits for the session thread before calling it hung. Every
/// wait here is on work that takes microseconds; the margin is for a loaded box.
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);

fn isolated_session(recents: PathBuf) -> EditorSession {
    EditorSession::default().with_launcher(LauncherService::with_recents_path(recents))
}

fn spawn_session(temp: &tempfile::TempDir) -> SessionThread {
    let recents = temp.path().join("recent-projects.toml");
    SessionThread::spawn(move || isolated_session(recents)).expect("spawn the session thread")
}

fn host_bound_specs() -> impl Iterator<Item = &'static RouteSpec> {
    ROUTE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .filter(|spec| spec.binding.host().is_some())
}

/// A request that satisfies `validate_argument_shape` for `spec`: every required
/// argument present and nothing else. The values are placeholders, so most
/// routes answer "not found" -- an answer both paths still owe identically.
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

const UUID_LEN: usize = 36;

fn uuid_at(bytes: &[u8], start: usize) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    if bytes.len() - start < UUID_LEN {
        return false;
    }
    let mut at = start;
    for (index, group) in GROUPS.iter().enumerate() {
        if index > 0 {
            if bytes[at] != b'-' {
                return false;
            }
            at += 1;
        }
        if !bytes[at..at + group].iter().all(u8::is_ascii_hexdigit) {
            return false;
        }
        at += group;
    }
    true
}

/// Replace every `Uuid::new_v4` shaped run with a fixed marker. Splices only
/// ASCII, so the result stays valid UTF-8.
fn mask_uuids(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut masked = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if uuid_at(bytes, index) {
            masked.extend_from_slice(b"<uuid>");
            index += UUID_LEN;
        } else {
            masked.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(masked).expect("masking splices ASCII only")
}

/// The comparable form of a response.
///
/// Two independently built sessions cannot agree on the identity they mint at
/// run time: the node and document ids that come from `Uuid::new_v4`, and the
/// temporary directory each one records its recent projects under. Masking both
/// keeps the differential about the transport -- does the handle answer what the
/// in-thread host answers -- instead of about randomness.
fn comparable(response: &EditorHostResponse, temp_token: &str) -> String {
    let encoded = acacia_editor_protocol::encode_response_or_fallback(response);
    mask_uuids(&encoded.replace(temp_token, "<session-temp>"))
}

fn temp_token(temp: &tempfile::TempDir) -> String {
    temp.path()
        .file_name()
        .expect("temp directory name")
        .to_string_lossy()
        .into_owned()
}

fn assert_send_sync_clone<T: Send + Sync + Clone>() {}

mod slow_command;

/// The handle's whole reason to exist: it can be moved to, and shared with,
/// other threads, which the session it speaks for never can.
#[test]
fn the_handle_is_send_sync_and_clone() {
    assert_send_sync_clone::<SessionHandle>();
}

/// The session is built on the session thread and every command runs there, so
/// nothing about it crosses a thread boundary.
#[test]
fn the_session_is_built_and_served_on_one_thread_of_its_own() {
    let temp = tempfile::tempdir().expect("tempdir");
    let recents = temp.path().join("recent-projects.toml");
    let (built, construction) = mpsc::channel::<(ThreadId, Option<String>)>();
    let thread = SessionThread::spawn(move || {
        let current = std::thread::current();
        built
            .send((current.id(), current.name().map(str::to_string)))
            .expect("report the construction thread");
        isolated_session(recents)
    })
    .expect("spawn the session thread");
    let handle = thread.handle();

    let (built_on, name) = construction
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the constructor ran");
    let (ran, service) = mpsc::channel::<ThreadId>();
    handle.run(move |_session| {
        ran.send(std::thread::current().id())
            .expect("report the serving thread");
        EditorHostResponse::success(None)
    });
    let served_on = service
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the command ran");

    assert_eq!(name.as_deref(), Some(SESSION_THREAD_NAME));
    assert_eq!(built_on, served_on, "the session moved between threads");
    assert_ne!(
        built_on,
        std::thread::current().id(),
        "the session was built on the calling thread"
    );
}

/// The round trip, route by route: every host-bound route driven through a
/// `SessionHandle` answers exactly what `EditorHost::dispatch` answers on an
/// equivalent in-thread session, hints included.
///
/// Neither session opens a project. That is what keeps the table safe to walk:
/// with no project path, the two routes that shell out to a toolchain
/// (`Build.BuildScripts` to dotnet, `Build.BuildPlayer` to the acacia CLI) fail
/// on `NoOpenProject` before spawning anything, so a unit test can drive all 153
/// routes without launching a build.
#[test]
fn every_host_bound_route_answers_the_same_through_the_handle() {
    let threaded_temp = tempfile::tempdir().expect("tempdir");
    let in_thread_temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&threaded_temp);
    let handle = thread.handle();
    let mut session = isolated_session(in_thread_temp.path().join("recent-projects.toml"));
    let host = EditorHost;
    let (threaded_token, in_thread_token) =
        (temp_token(&threaded_temp), temp_token(&in_thread_temp));

    let (mut queries, mut mutating) = (0, 0);
    for spec in host_bound_specs() {
        let request = request_for(spec);
        let through_handle = handle.dispatch_reply(request.clone());
        let in_thread = host.dispatch(&mut session, request);
        assert_eq!(
            comparable(&through_handle.response, &threaded_token),
            comparable(&in_thread, &in_thread_token),
            "route '{}' answers differently through the session handle",
            spec.api
        );
        assert_eq!(
            through_handle.hints,
            refresh_hints(&in_thread),
            "route '{}' carries different refresh hints through the session handle",
            spec.api
        );
        match spec.kind {
            RouteKind::Query => queries += 1,
            RouteKind::Command | RouteKind::CommandValue => mutating += 1,
        }
    }

    assert_eq!(
        queries, HOST_QUERY_ROUTES,
        "host-bound query route count moved"
    );
    assert_eq!(
        mutating, HOST_MUTATING_ROUTES,
        "host-bound mutating route count moved"
    );
}

/// A compound operation runs as one job on the session thread and brings its
/// own value back, so a driver that needs the session across several steps
/// never has to hold the session itself. Once the thread is gone there is no
/// value to bring back, and the caller is told rather than left waiting.
#[test]
fn a_compound_operation_runs_on_the_session_thread_and_returns_its_value() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();

    let ran_on = handle
        .with_session(|_session| std::thread::current().id())
        .expect("the operation ran");
    assert_ne!(
        ran_on,
        std::thread::current().id(),
        "the operation ran on the calling thread"
    );

    thread.stop().expect("the session thread stops cleanly");
    assert_eq!(
        handle.with_session(|_session| ()),
        None,
        "an operation after shutdown must report the closed thread"
    );
}

/// A query is served from the snapshot on the calling thread, so it answers
/// while the session thread is parked inside a command that has not replied yet.
#[test]
fn a_query_answers_while_the_session_thread_runs_a_slow_command() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let (started, running) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();

    let slow = std::thread::spawn({
        let handle = handle.clone();
        move || {
            handle.run(move |session| {
                started.send(()).expect("report the slow command started");
                released.recv().expect("wait to be released");
                EditorHost.dispatch(
                    session,
                    EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD),
                )
            })
        }
    });
    running
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the session thread picked up the slow command");

    // The session thread is now inside that command and cannot serve anything.
    let during = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    assert!(during.error.is_none(), "query while busy: {during:?}");
    assert_eq!(
        locked_flag(&during),
        Some(false),
        "the query observed a command that has not replied yet"
    );

    release.send(()).expect("release the slow command");
    let reply = slow.join().expect("the slow command's caller");
    assert!(
        reply.response.error.is_none(),
        "slow command: {:?}",
        reply.response
    );
}

/// Ordering: the session publishes before the reply is sent, so the next query
/// through the handle already observes the command. The hints the host has to
/// repaint from ride that same reply.
#[test]
fn a_query_after_a_command_observes_the_command_and_its_hints() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let reload_state = EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE);

    let before = handle.dispatch(reload_state.clone());
    assert_eq!(locked_flag(&before), Some(false));
    let version_before = handle.version();

    let locked = handle.dispatch_reply(EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD));
    assert!(
        locked.response.error.is_none(),
        "lock script reload: {:?}",
        locked.response
    );
    assert_eq!(
        locked.hints,
        vec![EditorRefreshHint::Project],
        "the reply did not carry the command's refresh hints"
    );
    assert!(
        handle.version() > version_before,
        "the command replied before it published"
    );

    let after = handle.dispatch(reload_state);
    assert_eq!(
        locked_flag(&after),
        Some(true),
        "the query did not observe the command that preceded it"
    );
}

/// Shutdown: stopping joins the thread, later commands report the closed thread
/// instead of hanging, and the last snapshot the session published outlives it.
#[test]
fn stopping_the_thread_joins_it_and_closes_every_handle() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let locked = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD));
    assert!(locked.error.is_none(), "lock script reload: {locked:?}");

    thread.stop().expect("the session thread stops cleanly");

    let after = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_UNLOCK_SCRIPT_RELOAD));
    assert_eq!(
        after,
        SessionHandle::closed().response,
        "a command after shutdown must report the closed thread"
    );
    let query = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    assert_eq!(
        locked_flag(&query),
        Some(true),
        "queries stopped answering from the published snapshot"
    );
}

/// A panic in a command takes the session down, because a session that unwound
/// mid-command has no defined state left to serve. What it must never do is
/// hang or answer nothing: the waiting caller gets an error, so does every later
/// one, queries keep answering, and joining reports the panic.
///
/// This test intentionally prints one `panicked at 'a route panicked'` line.
#[test]
fn a_panicking_command_replies_with_an_error_and_closes_the_thread() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();

    let reply = handle.run(|_session| -> EditorHostResponse { panic!("a route panicked") });
    assert_eq!(
        reply,
        SessionHandle::closed(),
        "the caller waiting on the panicking command was not told"
    );
    let later = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD));
    assert_eq!(
        later,
        SessionHandle::closed().response,
        "a later command did not report the closed thread"
    );
    assert_eq!(
        later.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::HostFailure)
    );
    let query = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    assert!(query.error.is_none(), "query after a panic: {query:?}");

    assert!(
        matches!(thread.stop(), Err(SessionThreadError::Panicked)),
        "joining a panicked session thread must report the panic"
    );
}
