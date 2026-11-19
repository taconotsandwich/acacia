//! Inspection across a real process boundary: the proxy spawns a process that
//! serves the real loop over a live world, and a fixture domain answers from it.
//!
//! That process is this test binary, run again as its own helper case, because a
//! provider registers in code and the compiled child registers none. It differs
//! from the compiled child in that alone: the wire, the service loop and the
//! runtime backend are the ones the editor drives.

use std::fs::File;
use std::io::{BufReader, Write, stdin};
use std::os::fd::FromRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use acacia_ecs::World;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node};
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_editor_play::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionRequest, InspectionUnavailable,
    PlayModeBackend, PlaySessionId,
};
use acacia_editor_runtime::{InspectionProvider, RuntimePlayBackend};
use tempfile::TempDir;
use uuid::Uuid;

use crate::serve;

/// Set for the helper case, so a run that includes ignored tests skips it.
const CHILD_VAR: &str = "ACACIA_INSPECTION_FIXTURE_CHILD";
const HELPER: &str = "tests::inspection::fixture_play_child";
/// The helper's wire. The test harness prints to stdout, so the script moves the
/// wire off it, and stdout goes nowhere.
const WIRE_FD: i32 = 9;
/// Long enough to start a process and enter a world on a loaded machine.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

const DOMAIN: &str = "fixture";
const GRAPH: Uuid = Uuid::from_u128(0x0f1c_0001);
const REVISION: u64 = 7;
const SOURCE_NODE: Uuid = Uuid::from_u128(0x0f1c_0002);
const EXIT_STATUS: i32 = 7;

const QUERY_EXIT: &[u8] = b"exit";
const QUERY_HANG: &[u8] = b"hang";
const QUERY_REFUSE: &[u8] = b"refuse";
/// Bytes a text format could not carry, and the byte that ends a frame.
const PAYLOAD_HEADER: [u8; 3] = [0xff, b'\n', 0x00];

/// A small domain: the query names a node of the running world, and the record
/// says which process captured it and how many captures that process has made.
#[derive(Default)]
struct FixtureProvider {
    captures: AtomicU32,
}

impl InspectionProvider for FixtureProvider {
    fn domain(&self) -> &str {
        DOMAIN
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        match query {
            QUERY_EXIT => std::process::exit(EXIT_STATUS),
            QUERY_HANG => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            QUERY_REFUSE => return Err("the fixture refuses".to_owned()),
            _ => {}
        }
        let id: Uuid = std::str::from_utf8(query)
            .map_err(|error| error.to_string())?
            .parse()
            .map_err(|error: uuid::Error| error.to_string())?;
        let entity = world
            .lookup_by_id(id)
            .ok_or_else(|| format!("no entity {id}"))?;
        let captures = self.captures.fetch_add(1, Ordering::SeqCst) + 1;
        let mut payload = PAYLOAD_HEADER.to_vec();
        payload.extend_from_slice(&captures.to_le_bytes());
        payload.extend_from_slice(&std::process::id().to_le_bytes());
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: world.get_entity_id(entity).ok_or("an entity without id")?,
                graph_revision: Some(GraphRevision {
                    graph: GRAPH,
                    revision: REVISION,
                }),
                execution: Some(u64::from(captures)),
                source_node: Some(SOURCE_NODE),
            },
            payload,
        }])
    }
}

/// What a fixture payload says, once its bytes are shown to have arrived intact.
struct Capture {
    count: u32,
    process: u32,
}

fn read_payload(record: &InspectionRecord) -> Capture {
    let (header, rest) = record.payload.split_at(PAYLOAD_HEADER.len());
    assert_eq!(header, PAYLOAD_HEADER, "the payload must arrive intact");
    let (count, process) = rest.split_at(4);
    Capture {
        count: u32::from_le_bytes(count.try_into().expect("a capture count")),
        process: u32::from_le_bytes(process.try_into().expect("a process id")),
    }
}

/// The served side, run in the process [`fixture_child`] starts.
#[test]
#[ignore = "subprocess helper"]
fn fixture_play_child() {
    if std::env::var_os(CHILD_VAR).is_none() {
        return;
    }
    // SAFETY: the script that started this process opened this descriptor for
    // it, and nothing else here names it, so the file is its only owner.
    let wire = unsafe { File::from_raw_fd(WIRE_FD) };
    let mut backend =
        RuntimePlayBackend::new().with_inspection_provider(FixtureProvider::default());
    serve::run(BufReader::new(stdin()), wire, &mut backend, None)
        .expect("the service loop must serve until the host is done");
}

/// A process serving [`fixture_play_child`], behind the proxy the editor uses.
fn fixture_child(project: &TempDir) -> IpcPlayBackend {
    let script = project.path().join("fixture-child.sh");
    let test_binary = std::env::current_exe().expect("a test binary must know its path");
    write_executable(
        &script,
        &format!(
            "#!/bin/sh\n{CHILD_VAR}=1 exec '{}' --exact {HELPER} --ignored --nocapture \
             {WIRE_FD}>&1 >/dev/null\n",
            test_binary.display()
        ),
    );
    IpcPlayBackend::spawn_with_timeout(&script, CHILD_TIMEOUT)
        .expect("the fixture child must spawn")
}

/// Write through a child of its own, so that no concurrently forked process can
/// inherit a writable descriptor and cause ETXTBSY when the script is started.
fn write_executable(path: &Path, contents: &str) {
    let mut writer = Command::new("tee")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("tee must start");
    // The handle drops at the end of the statement, closing tee's input.
    writer
        .stdin
        .take()
        .expect("tee must have an input")
        .write_all(contents.as_bytes())
        .expect("tee must take the script");
    assert!(writer.wait().expect("tee must finish").success());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("the script must become executable");
}

fn asking(session: PlaySessionId, query: &[u8]) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: DOMAIN.to_owned(),
        query: query.to_vec(),
    }
}

fn asking_for_the_root(session: PlaySessionId) -> InspectionRequest {
    asking(session, minimal_node().id.to_string().as_bytes())
}

/// A fixture child in a session of the minimal world.
fn entered(project: &TempDir) -> (IpcPlayBackend, PlaySessionId) {
    let mut backend = fixture_child(project);
    backend
        .enter(&minimal_world(), project.path())
        .expect("the fixture child must enter the world");
    let session = backend
        .inspection_session()
        .expect("an entered child must report its session");
    (backend, session)
}

#[test]
fn a_snapshot_comes_from_the_other_process_with_all_four_identities() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);
    let stepped = backend.step(2).expect("the session must step");

    let snapshot = backend
        .inspect(asking_for_the_root(session))
        .expect("the fixture must answer");

    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, DOMAIN);
    assert_eq!(snapshot.frame, stepped.frame);
    assert_eq!(snapshot.records.len(), 1);
    assert_eq!(
        snapshot.records[0].identity,
        InspectionIdentity {
            entity: minimal_node().id,
            graph_revision: Some(GraphRevision {
                graph: GRAPH,
                revision: REVISION,
            }),
            execution: Some(1),
            source_node: Some(SOURCE_NODE),
        }
    );
    let capture = read_payload(&snapshot.records[0]);
    assert_eq!(Some(capture.process), backend.child_id());
    assert_ne!(
        capture.process,
        std::process::id(),
        "the answer must have crossed a process boundary"
    );
}

#[test]
fn a_request_for_an_earlier_session_is_refused_before_it_reaches_the_provider() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, earlier) = entered(&project);
    backend.exit().expect("the session must end");

    assert_eq!(backend.inspection_session(), None);
    assert_eq!(
        backend.inspect(asking_for_the_root(earlier)),
        Err(InspectionUnavailable::NoSession)
    );

    backend
        .enter(&minimal_world(), project.path())
        .expect("the child must enter the world again");
    let running = backend
        .inspection_session()
        .expect("the child must report the new session");
    assert_ne!(running, earlier);
    assert_eq!(
        backend.inspect(asking_for_the_root(earlier)),
        Err(InspectionUnavailable::StaleSession {
            requested: earlier,
            answered_by: running,
        })
    );

    let snapshot = backend
        .inspect(asking_for_the_root(running))
        .expect("the running session must answer");
    assert_eq!(snapshot.session, running);
    assert_eq!(
        read_payload(&snapshot.records[0]).count,
        1,
        "the stale requests must not have reached the provider"
    );
}

#[test]
fn a_session_that_ends_with_the_request_open_answers_that_it_ended() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);

    let reply = backend.inspect(asking(session, QUERY_EXIT));
    let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
        panic!("the request must end with the session, got {reply:?}");
    };
    assert!(
        detail.contains(&format!("status {EXIT_STATUS}")),
        "the answer must say how the process ended, got {detail}"
    );

    assert_eq!(backend.inspection_session(), None);
    let reply = backend.inspect(asking_for_the_root(session));
    assert!(
        matches!(reply, Err(InspectionUnavailable::SessionEnded { .. })),
        "a later request must get the same answer, got {reply:?}"
    );
}

#[test]
fn a_session_that_stops_answering_cannot_hold_a_request_past_its_deadline() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);
    backend.set_deadline(Instant::now() + Duration::from_secs(2));

    let started = Instant::now();
    let reply = backend.inspect(asking(session, QUERY_HANG));
    let waited = started.elapsed();

    assert!(
        matches!(reply, Err(InspectionUnavailable::SessionEnded { .. })),
        "the request must end with the session, got {reply:?}"
    );
    assert!(
        waited < CHILD_TIMEOUT / 2,
        "the deadline must end the request, waited {waited:?}"
    );
}

#[test]
fn a_domain_that_cannot_answer_says_why_and_the_session_carries_on() {
    let project = tempfile::tempdir().expect("a project directory");
    let (mut backend, session) = entered(&project);

    assert_eq!(
        backend.inspect(InspectionRequest {
            session,
            domain: "nobody".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::UnknownDomain {
            domain: "nobody".to_owned(),
        })
    );
    assert_eq!(
        backend.inspect(asking(session, QUERY_REFUSE)),
        Err(InspectionUnavailable::ProviderFailed {
            domain: DOMAIN.to_owned(),
            detail: "the fixture refuses".to_owned(),
        })
    );

    assert_eq!(backend.inspection_session(), Some(session));
    backend
        .inspect(asking_for_the_root(session))
        .expect("the session must still answer");
}

/// The editor's own entry points over the same process: nothing here touches a
/// world, because the world is not in this process.
#[test]
fn the_editor_inspects_a_session_running_in_another_process() {
    let project = tempfile::tempdir().expect("a project directory");
    let world = minimal_world();
    let mut state = EditorState::default();
    state.set_project(
        "Inspected",
        project.path().to_str().expect("a utf-8 project path"),
        "Ready",
    );
    state.set_world_document("assets/worlds/main.acacia", &world.header);
    state.set_nodes(vec![Node::from_node_data(minimal_node())]);
    let child = fixture_child(&project);
    let process = child.child_id();
    let mut session = EditorSession::from_state(state);
    session
        .install_play_backend(child)
        .expect("the fixture child must install");

    assert_eq!(session.play_inspection_session(), None);
    assert!(
        session
            .enter_play_mode()
            .expect("the session must enter")
            .is_success()
    );
    let running = session
        .play_inspection_session()
        .expect("Play must report its session");

    let snapshot = session
        .inspect_play(asking_for_the_root(running))
        .expect("the running session must answer");
    assert_eq!(snapshot.session, running);
    assert_eq!(snapshot.records[0].identity.entity, minimal_node().id);
    assert_eq!(Some(read_payload(&snapshot.records[0]).process), process);

    session.exit_play_mode().expect("the session must exit");
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking_for_the_root(running)),
        Err(InspectionUnavailable::NoSession)
    );
}
