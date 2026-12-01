//! Inspecting the running session from the editor. The session may be behind a
//! pipe, so all the editor has is what the backend answers, and an answer from
//! the wrong session stops here.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_node::NodeFile;

use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_inspection::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use uuid::Uuid;

use crate::host::EditorHost;
use crate::play::{PlayError, PlayModeBackend, PlayStepResult, PlayViewport};

use super::EditorSession;
use super::play::lamp_session;

#[derive(Debug, Default)]
struct Game {
    running: Option<PlaySessionId>,
    /// The session answers claim to be from, when not the running one.
    answers_as: Option<PlaySessionId>,
    /// What the running session says instead of answering.
    refuses_with: Option<InspectionUnavailable>,
    /// How many requests reached the backend.
    asked: usize,
    /// What the session sees.
    records: Vec<InspectionRecord>,
    /// The query or command the session last received.
    received: Vec<u8>,
}

type SharedGame = Arc<Mutex<Game>>;

#[derive(Debug)]
struct RunningGame(SharedGame);

impl PlayModeBackend for RunningGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _world: &NodeFile, _project_root: &Path) -> Result<PlayStepResult, PlayError> {
        self.0.lock().unwrap().running = Some(PlaySessionId::fresh());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.0.lock().unwrap().running = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.0.lock().unwrap().running.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().running
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut game = self.0.lock().unwrap();
        game.asked += 1;
        game.received = request.query;
        if let Some(reason) = game.refuses_with.clone() {
            return Err(reason);
        }
        Ok(InspectionSnapshot {
            session: game.answers_as.or(game.running).unwrap(),
            domain: request.domain,
            frame: 12,
            records: game.records.clone(),
        })
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.inspect(request)
    }
}

fn playing() -> (EditorSession, SharedGame, PlaySessionId) {
    let game = SharedGame::default();
    let mut session = lamp_session();
    session.install_play_backend(RunningGame(Arc::clone(&game))).unwrap();
    assert!(session.enter_play_mode().unwrap().is_success());
    let running = session.play_inspection_session().expect("Play must report its session");
    (session, game, running)
}

fn asking(session: PlaySessionId) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: "fixture".to_owned(),
        query: Vec::new(),
    }
}

#[test]
fn a_snapshot_of_the_running_session_reaches_the_caller_paused_or_not() {
    let (mut session, _, running) = playing();
    let expected = InspectionSnapshot {
        session: running,
        domain: "fixture".to_owned(),
        frame: 12,
        records: Vec::new(),
    };

    assert_eq!(session.inspect_play(asking(running)), Ok(expected.clone()));

    assert!(session.pause_play_mode().unwrap().is_success());
    assert_eq!(session.play_inspection_session(), Some(running));
    assert_eq!(session.inspect_play(asking(running)), Ok(expected));
}

#[test]
fn a_snapshot_from_an_earlier_session_is_refused() {
    let (mut session, game, running) = playing();
    let earlier = PlaySessionId::fresh();
    game.lock().unwrap().answers_as = Some(earlier);

    assert_eq!(
        session.inspect_play(asking(running)),
        Err(InspectionUnavailable::StaleSession {
            requested: running,
            answered_by: earlier,
        })
    );
}

#[test]
fn a_session_that_cannot_answer_says_so_to_the_caller() {
    let (mut session, game, running) = playing();
    let ended = InspectionUnavailable::SessionEnded {
        detail: "the process exited".to_owned(),
    };
    game.lock().unwrap().refuses_with = Some(ended.clone());

    assert_eq!(session.inspect_play(asking(running)), Err(ended));
}

#[test]
fn outside_play_there_is_nothing_to_inspect_and_the_backend_is_not_asked() {
    let any_session = PlaySessionId::fresh();

    let mut session = lamp_session();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(any_session)),
        Err(InspectionUnavailable::NoSession)
    );

    let game = SharedGame::default();
    session.install_play_backend(RunningGame(Arc::clone(&game))).unwrap();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(any_session)),
        Err(InspectionUnavailable::NoSession)
    );

    assert!(session.enter_play_mode().unwrap().is_success());
    let running = session.play_inspection_session().unwrap();
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(running)),
        Err(InspectionUnavailable::NoSession)
    );

    assert_eq!(game.lock().unwrap().asked, 0);
}

#[test]
fn a_command_reaches_the_running_session_and_an_answer_from_another_is_refused() {
    let (mut session, game, running) = playing();

    let answer = session
        .command_play(asking(running))
        .expect("the running session must answer");
    assert_eq!(answer.session, running);
    assert_eq!(game.lock().unwrap().asked, 1);

    let other = PlaySessionId::fresh();
    game.lock().unwrap().answers_as = Some(other);
    assert_eq!(
        session.command_play(asking(running)),
        Err(InspectionUnavailable::StaleSession {
            requested: running,
            answered_by: other,
        })
    );
    game.lock().unwrap().answers_as = None;

    session.exit_play_mode().unwrap();
    let asked = game.lock().unwrap().asked;
    assert_eq!(
        session.command_play(asking(running)),
        Err(InspectionUnavailable::NoSession)
    );
    assert_eq!(game.lock().unwrap().asked, asked, "outside Play nothing is asked");
}

const PLAY_INSPECTION_SESSION: &str = "Acacia.Editor.Inspection.Play.Session";
const PLAY_INSPECT: &str = "Acacia.Editor.Inspection.Play.Inspect";
const PLAY_INSPECTION_COMMAND: &str = "Acacia.Editor.Inspection.Play.Command";

fn route_value(session: &mut EditorSession, request: EditorHostRequest) -> EditorHostValue {
    let response = EditorHost::new().dispatch(session, request);
    assert_eq!(response.error, None);
    response.value.expect("the route must answer with a value")
}

fn field<'a>(value: &'a EditorHostValue, name: &str) -> &'a EditorHostValue {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected an object, got {value:?}");
    };
    &fields[name]
}

fn inspect_route(session: PlaySessionId) -> EditorHostRequest {
    EditorHostRequest::new(PLAY_INSPECT)
        .with_argument("session", session.to_string().into())
        .with_argument("domain", "fixture".into())
}

#[test]
fn a_panel_learns_the_session_it_must_name_from_the_route() {
    let (mut session, _, running) = playing();

    let answer = route_value(&mut session, EditorHostRequest::new(PLAY_INSPECTION_SESSION));
    assert_eq!(field(&answer, "session"), &EditorHostValue::String(running.to_string()));

    session.exit_play_mode().unwrap();
    let answer = route_value(&mut session, EditorHostRequest::new(PLAY_INSPECTION_SESSION));
    assert_eq!(field(&answer, "session"), &EditorHostValue::Null);
}

#[test]
fn a_panel_reads_every_identity_of_a_record_and_exact_ids_survive_the_route() {
    let (mut session, game, running) = playing();
    let (entity, graph, node) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    // Above what a double holds exactly, as a hash revision always is.
    let revision = u64::MAX - 2;
    game.lock().unwrap().records = vec![
        InspectionRecord {
            identity: InspectionIdentity {
                entity,
                graph_revision: Some(GraphRevision { graph, revision }),
                execution: Some(7),
                source_node: Some(node),
            },
            payload: vec![0, 1, 2, 255],
        },
        InspectionRecord {
            identity: InspectionIdentity {
                entity,
                graph_revision: None,
                execution: None,
                source_node: None,
            },
            payload: Vec::new(),
        },
    ];

    let answer = route_value(&mut session, inspect_route(running));

    assert_eq!(field(&answer, "status").as_str(), Some("ok"));
    assert_eq!(field(&answer, "session").as_str(), Some(running.to_string().as_str()));
    assert_eq!(field(&answer, "frame").as_u64(), Some(12));
    let EditorHostValue::List(records) = field(&answer, "records") else {
        panic!("expected the records");
    };
    assert_eq!(field(&records[0], "entity").as_str(), Some(entity.to_string().as_str()));
    assert_eq!(field(&records[0], "graph").as_str(), Some(graph.to_string().as_str()));
    assert_eq!(field(&records[0], "revision").as_u64(), Some(revision));
    assert_eq!(field(&records[0], "execution").as_u64(), Some(7));
    assert_eq!(
        field(&records[0], "sourceNode").as_str(),
        Some(node.to_string().as_str())
    );
    assert_eq!(
        STANDARD
            .decode(field(&records[0], "payload").as_str().unwrap())
            .unwrap(),
        vec![0, 1, 2, 255]
    );
    assert_eq!(field(&records[1], "graph"), &EditorHostValue::Null);
    assert_eq!(field(&records[1], "revision"), &EditorHostValue::Null);
    assert_eq!(field(&records[1], "execution"), &EditorHostValue::Null);
    assert_eq!(field(&records[1], "sourceNode"), &EditorHostValue::Null);
}

#[test]
fn a_panel_naming_an_old_session_is_told_so() {
    let (mut session, _, running) = playing();
    let old = PlaySessionId::fresh();

    let answer = route_value(&mut session, inspect_route(old));

    assert_eq!(field(&answer, "status").as_str(), Some("unavailable"));
    assert_eq!(field(&answer, "reason").as_str(), Some("stale_session"));
    assert!(
        field(&answer, "detail")
            .as_str()
            .is_some_and(|detail| !detail.is_empty())
    );

    assert_eq!(
        field(&route_value(&mut session, inspect_route(running)), "status").as_str(),
        Some("ok")
    );
}

#[test]
fn a_command_crosses_the_route_as_the_domains_own_bytes() {
    let (mut session, game, running) = playing();
    let sent = vec![9, 0, 255];

    let answer = route_value(
        &mut session,
        EditorHostRequest::new(PLAY_INSPECTION_COMMAND)
            .with_argument("session", running.to_string().into())
            .with_argument("domain", "fixture".into())
            .with_argument("command", STANDARD.encode(&sent).into()),
    );

    assert_eq!(field(&answer, "status").as_str(), Some("ok"));
    assert_eq!(game.lock().unwrap().received, sent);
}

#[test]
fn bytes_a_route_cannot_read_are_the_callers_mistake() {
    let (mut session, game, running) = playing();

    let refused = |response: EditorHostResponse| response.error.map(|error| error.kind);

    let response = EditorHost::new().dispatch(
        &mut session,
        inspect_route(running).with_argument("query", "not base64!".into()),
    );
    assert_eq!(refused(response), Some(EditorHostErrorKind::InvalidArguments));
    let response = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new(PLAY_INSPECT)
            .with_argument("session", "not a session".into())
            .with_argument("domain", "fixture".into()),
    );
    assert_eq!(refused(response), Some(EditorHostErrorKind::InvalidArguments));
    assert_eq!(game.lock().unwrap().asked, 0);
}

#[test]
fn editor_session_serves_inspection_through_transport_port() {
    let (mut session, game, running) = playing();
    let transport: &mut dyn InspectionTransport = &mut session;
    assert_eq!(transport.session(), Some(running));

    let snapshot = transport
        .capture(asking(running))
        .expect("capture through InspectionTransport succeeds");
    assert_eq!(snapshot.session, running);
    assert_eq!(snapshot.frame, 12);

    let updated = transport
        .command(InspectionRequest {
            session: running,
            domain: "fixture".to_owned(),
            query: vec![7, 8],
        })
        .expect("command through InspectionTransport succeeds");
    assert_eq!(updated.session, running);
    assert_eq!(game.lock().unwrap().received, vec![7, 8]);
}
