//! Cases for the IPC-proxy backend: what it puts on the wire for each trait
//! call, what it makes of the answer, and what it does when there is no answer.
//!
//! Two kinds of far end appear here. Most cases run against a scripted peer on
//! the other side of a socket pair, which is the only way to hand the proxy a
//! wrong answer on purpose. The failure cases that need a real process use tiny
//! shell children, and one smoke case uses the compiled play child named by
//! `ACACIA_PLAY_CHILD_PATH`. The full lifecycle contract belongs to the
//! backend-agnostic suite, not here.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::backend_contract::{minimal_node, minimal_world, WORLD_NAME};
use crate::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use crate::ipc_backend::{configured_child, IpcPlayBackend, CHILD_PATH_VAR, REQUEST_TIMEOUT};
use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayInput, PlayInputState, PlayLog,
    PlayModeBackend, PlayStepResult, PlayViewport, RenderedFrame, ScriptReloadMode,
    ScriptReloadResult,
};

/// A play viewport of the given size, otherwise as a fresh window opens.
fn sized(width: u32, height: u32) -> PlayViewport {
    PlayViewport {
        width,
        height,
        ..PlayViewport::default()
    }
}

/// Decides the answer to one request, or `None` to stop answering and close the
/// stream, which is how a case stages an end of stream mid-call.
type Answer = fn(u64, &Request) -> Option<ResponseEnvelope>;

/// The far end of an in-memory transport, and the labels of every request it
/// saw.
struct Peer {
    handle: JoinHandle<Vec<String>>,
}

impl Peer {
    /// Wait for the peer to finish and take its record of the conversation.
    ///
    /// The peer stops on a shutdown request, so this returns once the backend it
    /// serves has been dropped.
    fn conversation(self) -> Vec<String> {
        self.handle.join().expect("the peer thread must not panic")
    }
}

/// Wire a backend to a peer that answers with `answer`.
fn connect(answer: Answer) -> (IpcPlayBackend, Peer) {
    let (host, peer) = UnixStream::pair().expect("a socket pair must be available");
    let answers = host.try_clone().expect("the host end must clone");
    let backend = IpcPlayBackend::over_transport(answers, host, REQUEST_TIMEOUT);
    let handle = std::thread::spawn(move || serve_peer(peer, answer));
    (backend, Peer { handle })
}

/// Read requests until the stream ends or a shutdown is asked for, answering
/// each call with `answer` and recording what arrived. A one-way message is
/// recorded under `-` and never answered, as the play child treats it.
fn serve_peer(peer: UnixStream, answer: Answer) -> Vec<String> {
    let mut writer = peer.try_clone().expect("the peer end must clone");
    let mut reader = BufReader::new(peer);
    let mut seen = Vec::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return seen,
            Ok(_) => {}
        }
        let envelope: RequestEnvelope =
            ipc::decode(&line).expect("the proxy must send request frames");
        let Some(id) = envelope.id else {
            seen.push(format!("- {}", label(&envelope.request)));
            continue;
        };
        seen.push(format!("{id} {}", label(&envelope.request)));

        // Shutdown is answered by the peer itself, not by the case's script, so
        // that dropping a backend always ends the thread.
        let reply = if matches!(envelope.request, Request::Shutdown) {
            ResponseEnvelope::to(id, Response::ShutdownAck)
        } else {
            match answer(id, &envelope.request) {
                Some(reply) => reply,
                None => return seen,
            }
        };
        let frame = ipc::encode(&reply).expect("an answer must encode");
        if writer.write_all(frame.as_bytes()).is_err() || writer.flush().is_err() {
            return seen;
        }
        if matches!(envelope.request, Request::Shutdown) {
            return seen;
        }
    }
}

/// One request as a line the forwarding case can compare against: the method,
/// and the arguments that make it that call rather than another.
fn label(request: &Request) -> String {
    match request {
        Request::SetViewport { viewport } => {
            format!("SetViewport {}x{}", viewport.width, viewport.height)
        }
        Request::Enter {
            world,
            project_root,
        } => format!("Enter {} at {}", world.header.name, project_root.display()),
        Request::Step { frames } => format!("Step {frames}"),
        Request::Exit => "Exit".to_owned(),
        Request::Snapshot => "Snapshot".to_owned(),
        Request::UiCanvasSnapshots => "UiCanvasSnapshots".to_owned(),
        Request::InputState => "InputState".to_owned(),
        Request::SendCommand {
            script,
            field,
            value,
        } => format!("SendCommand {script}.{field}={value}"),
        Request::Input(PlayInput::Keys(keys)) => format!("Input keys {}", keys.join("+")),
        Request::Input(PlayInput::Text(text)) => format!("Input text {text}"),
        Request::Input(PlayInput::Pointer { x, y, buttons }) => {
            format!("Input pointer {x},{y} {}", buttons.join("+"))
        }
        Request::RenderFrame {
            world,
            project_root,
            width,
            height,
            output,
        } => format!(
            "RenderFrame {} from {} at {width}x{height} to {}",
            world.header.name,
            project_root.display(),
            output.display()
        ),
        Request::BakeNavmesh {
            vertices,
            indices,
            params,
        } => format!(
            "BakeNavmesh {} vertices {} indices radius {:?}",
            vertices.len(),
            indices.len(),
            params.agent_radius
        ),
        Request::ApplyNode { node, .. } => format!("ApplyNode {}", &*node.name),
        Request::ReloadScripts { project_root } => {
            format!("ReloadScripts {}", project_root.display())
        }
        Request::IsActive => "IsActive".to_owned(),
        Request::ScriptsLoaded => "ScriptsLoaded".to_owned(),
        Request::Shutdown => "Shutdown".to_owned(),
    }
}

/// A well-behaved child: the response variant the play child's own dispatch
/// would produce for each request, carrying a payload the case can recognize.
fn answer_well(id: u64, request: &Request) -> Option<ResponseEnvelope> {
    let response = match request {
        Request::SetViewport { .. }
        | Request::Exit
        | Request::SendCommand { .. }
        | Request::Input(_)
        | Request::ApplyNode { .. } => Response::Ack(Ok(())),
        Request::Enter { .. } => Response::Step(Ok(PlayStepResult {
            frame: 0,
            logs: vec![PlayLog::info("entered")],
        })),
        Request::Step { frames } => Response::Step(Ok(PlayStepResult {
            frame: u64::from(*frames),
            logs: Vec::new(),
        })),
        Request::Snapshot => Response::Snapshot(Ok(minimal_world())),
        Request::UiCanvasSnapshots => Response::UiCanvasSnapshots(Ok(Vec::new())),
        Request::InputState => Response::InputState(Ok(PlayInputState {
            pending_events: 7,
            ..PlayInputState::default()
        })),
        Request::RenderFrame {
            width,
            height,
            output,
            ..
        } => Response::RenderFrame(Ok(RenderedFrame {
            path: output.clone(),
            width: *width,
            height: *height,
            non_blank: true,
            mean_luma: 0.5,
        })),
        Request::BakeNavmesh { .. } => Response::BakeNavmesh(Ok(NavBakeReport {
            polygon_count: 3,
            vertex_count: 9,
            bounds_min: [-1.0, 0.0, -1.0],
            bounds_max: [1.0, 2.0, 1.0],
        })),
        Request::ReloadScripts { .. } => Response::ReloadScripts(Ok(ScriptReloadResult {
            mode: ScriptReloadMode::Patch,
            message: "reloaded".to_owned(),
        })),
        Request::IsActive => Response::Flag(true),
        Request::ScriptsLoaded => Response::Flag(false),
        Request::Shutdown => Response::ShutdownAck,
    };
    Some(ResponseEnvelope::to(id, response))
}

fn answer_with_a_predicate(id: u64, _request: &Request) -> Option<ResponseEnvelope> {
    Some(ResponseEnvelope::to(id, Response::Flag(true)))
}

fn answer_invalid(_id: u64, _request: &Request) -> Option<ResponseEnvelope> {
    Some(ResponseEnvelope::invalid("that frame is not a request"))
}

fn answer_with_a_foreign_id(id: u64, _request: &Request) -> Option<ResponseEnvelope> {
    Some(ResponseEnvelope::to(id + 100, Response::Ack(Ok(()))))
}

fn answer_nothing(_id: u64, _request: &Request) -> Option<ResponseEnvelope> {
    None
}

#[test]
fn every_trait_method_forwards_one_request_and_reads_its_answer() {
    let (mut backend, peer) = connect(answer_well);
    let world = minimal_world();
    let project_root = Path::new("/projects/demo");

    backend
        .set_viewport(sized(320, 240))
        .expect("a forwarded viewport must be accepted");
    let entered = backend
        .enter(&world, project_root)
        .expect("a forwarded enter must be accepted");
    assert_eq!(entered.frame, 0);
    assert_eq!(entered.logs.len(), 1, "the child's logs must come back");
    assert_eq!(
        backend.step(3).expect("a forwarded step must answer").frame,
        3,
        "the step answer must be the one the child sent"
    );
    assert_eq!(
        backend
            .snapshot()
            .expect("a forwarded snapshot must answer")
            .header
            .name,
        WORLD_NAME,
        "the snapshot world must be the one the child sent"
    );
    assert!(backend
        .ui_canvas_snapshots()
        .expect("forwarded ui snapshots must answer")
        .is_empty());
    assert_eq!(
        backend
            .input_state()
            .expect("a forwarded input state must answer")
            .pending_events,
        7
    );
    backend
        .send_command("Chess", "move", "e2e4")
        .expect("a forwarded command must be accepted");
    backend
        .send_input(PlayInput::Keys(vec![
            "Space".to_owned(),
            "ArrowLeft".to_owned(),
        ]))
        .expect("forwarded keys must be queued");
    backend
        .send_input(PlayInput::Text("hello".to_owned()))
        .expect("forwarded text must be queued");
    backend
        .send_input(PlayInput::Pointer {
            x: 4.5,
            y: 8.25,
            buttons: vec!["LeftButton".to_owned()],
        })
        .expect("a forwarded pointer must be queued");
    let frame = backend
        .render_frame(&world, project_root, 64, 32, Path::new("/frames/one.png"))
        .expect("a forwarded render must answer");
    assert_eq!((frame.width, frame.height), (64, 32));
    assert_eq!(frame.path, Path::new("/frames/one.png"));
    let report = backend
        .bake_navmesh(
            &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            &[0, 1, 2],
            &NavBakeParams {
                agent_radius: Some(0.5),
                ..NavBakeParams::default()
            },
        )
        .expect("a forwarded bake must answer");
    assert_eq!(report.polygon_count, 3);
    backend
        .apply_node(&minimal_node(), &LiveNodeEdit::Active)
        .expect("a forwarded node edit must be accepted");
    assert_eq!(
        backend
            .reload_scripts(project_root)
            .expect("a forwarded reload must answer")
            .mode,
        ScriptReloadMode::Patch
    );
    assert!(backend.is_active(), "a Flag(true) answer must read as true");
    assert!(
        !backend.scripts_loaded(),
        "a Flag(false) answer must read as false"
    );
    backend.exit().expect("a forwarded exit must be accepted");

    drop(backend);

    assert_eq!(
        peer.conversation(),
        vec![
            "1 SetViewport 320x240",
            "2 Enter BackendContractWorld at /projects/demo",
            "3 Step 3",
            "4 Snapshot",
            "5 UiCanvasSnapshots",
            "6 InputState",
            "7 SendCommand Chess.move=e2e4",
            "- Input keys Space+ArrowLeft",
            "- Input text hello",
            "- Input pointer 4.5,8.25 LeftButton",
            "8 RenderFrame BackendContractWorld from /projects/demo at 64x32 to /frames/one.png",
            "9 BakeNavmesh 9 vertices 3 indices radius Some(0.5)",
            "10 ApplyNode ContractRoot",
            "11 ReloadScripts /projects/demo",
            "12 IsActive",
            "13 ScriptsLoaded",
            "14 Exit",
            "15 Shutdown",
        ],
        "each call must send exactly one request, in order, with a fresh id"
    );
}

#[test]
fn one_way_input_is_never_answered_and_leaves_the_ids_in_step() {
    let (mut backend, peer) = connect(answer_well);

    backend
        .send_input(PlayInput::Keys(vec!["Space".to_owned()]))
        .expect("keys must be queued");
    assert_eq!(
        backend
            .step(2)
            .expect("the step behind an input must answer")
            .frame,
        2,
        "the step must read its own answer, not one for the input"
    );
    for text in ["a", "b"] {
        backend
            .send_input(PlayInput::Text(text.to_owned()))
            .expect("text must be queued");
    }
    assert!(
        backend.is_active(),
        "the predicate must read its own answer"
    );

    drop(backend);
    assert_eq!(
        peer.conversation(),
        vec![
            "- Input keys Space",
            "1 Step 2",
            "- Input text a",
            "- Input text b",
            "2 IsActive",
            "3 Shutdown",
        ],
        "inputs must travel in order, without ids, between the calls"
    );
}

#[test]
fn an_answer_of_the_wrong_shape_fails_the_call_and_keeps_the_channel() {
    let (mut backend, peer) = connect(answer_with_a_predicate);

    let stepped = backend
        .step(1)
        .expect_err("a predicate answer to a step must not be read as frames");
    let message = stepped.to_string();
    assert!(
        message.contains("Step") && message.contains("Flag"),
        "the failure must name the call and what came back, got {message}"
    );

    // The child stayed in sync -- one answer per request -- so the next call
    // reaches it and fails on its own terms.
    let exited = backend
        .exit()
        .expect_err("a predicate answer to an exit must not be read as an acknowledgement");
    assert!(
        exited.to_string().contains("Ack"),
        "the second failure must name its own call, got {exited}"
    );

    drop(backend);
    assert_eq!(
        peer.conversation().len(),
        3,
        "both calls must have been sent"
    );
}

#[test]
fn a_rejected_frame_is_reported_as_the_child_read_it() {
    let (mut backend, peer) = connect(answer_invalid);

    let error = backend
        .set_viewport(sized(1, 1))
        .expect_err("an invalid-frame answer must fail the call");
    assert!(
        error.to_string().contains("that frame is not a request"),
        "the child's own words must reach the host, got {error}"
    );

    drop(backend);
    assert_eq!(peer.conversation().len(), 2, "the channel must stay open");
}

#[test]
fn an_answer_to_another_request_retires_the_channel() {
    let (mut backend, peer) = connect(answer_with_a_foreign_id);

    let error = backend
        .exit()
        .expect_err("an answer carrying another id must fail the call");
    let message = error.to_string();
    assert!(
        message.contains("request 1") && message.contains("101"),
        "the failure must name both ids, got {message}"
    );

    // The answer stream is no longer in step with the calls, so nothing further
    // is written: the next call repeats the failure that retired the channel.
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message,
        "a retired channel must keep reporting the failure that retired it"
    );
    assert!(
        !backend.is_active(),
        "a predicate on a retired channel must read as inactive"
    );

    drop(backend);
    assert_eq!(
        peer.conversation(),
        vec!["1 Exit"],
        "no request may follow the one that retired the channel"
    );
}

#[test]
fn an_answer_stream_that_ends_mid_call_fails_the_call() {
    let (mut backend, peer) = connect(answer_nothing);

    let error = backend
        .step(1)
        .expect_err("an unanswered call must fail rather than block");
    let message = error.to_string();
    assert!(
        message.contains("closed its answer stream"),
        "the failure must say the stream ended, got {message}"
    );
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message
    );

    drop(backend);
    assert_eq!(peer.conversation(), vec!["1 Step 1"]);
}

// Pass script text to the installed interpreter so concurrent process creation
// cannot inherit a writable executable fixture and cause Linux ETXTBSY.
fn child_command(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(script);
    command
}

#[test]
fn a_child_that_exits_before_answering_fails_the_call_with_its_status() {
    let mut child = child_command("#!/bin/sh\nexit 3\n");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT)
        .expect("a child that exits at once still starts");

    let error = backend
        .set_viewport(sized(320, 240))
        .expect_err("a call to a dead child must fail rather than block");
    let message = error.to_string();
    assert!(
        message.contains("the process exited with status 3"),
        "the failure must carry the child's exit status, got {message}"
    );
    assert_eq!(
        backend
            .step(1)
            .expect_err("a dead child must stay dead")
            .to_string(),
        message,
        "later calls must repeat the failure without touching the pipes"
    );
    assert!(!backend.is_active());

    assert!(
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .is_some(),
        "the child must have been reaped"
    );
}

#[test]
fn a_child_that_answers_with_garbage_fails_the_call_with_a_decode_error() {
    // The child reads the request first, so the answer -- not a broken pipe --
    // is what fails the call.
    let mut child = child_command("#!/bin/sh\nread request\nprintf garbage\nexit 7\n");
    // `snapshot` observes through `&self`, so the proxy needs no mutable
    // binding here.
    let backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT)
        .expect("a stand-in child must spawn");

    let error = backend
        .snapshot()
        .expect_err("an answer that is not a frame must fail the call");
    let message = error.to_string();
    assert!(
        message.contains("not a response frame"),
        "the failure must report the decode error, got {message}"
    );
    assert!(
        message.contains("the process exited with status 7"),
        "the failure must also carry the child's exit status, got {message}"
    );

    assert!(
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .is_some(),
        "the child must have been reaped"
    );
}

/// A child that takes a request and then says nothing must not hold the caller.
///
/// The deadline is what ends the call, and ending it is not enough on its own:
/// the child is killed and reaped there and then, so nothing is left running
/// behind a proxy that will never read its pipe again.
#[test]
fn a_child_that_never_answers_is_killed_by_the_deadline() {
    let mut child = child_command("#!/bin/sh\nread request\nexec sleep 30\n");
    // `snapshot` observes through `&self`, so both calls below need no mutable
    // binding.
    let backend = IpcPlayBackend::spawn_command(&mut child, Duration::from_millis(200))
        .expect("a stand-in child must spawn");

    let started = Instant::now();
    let error = backend
        .snapshot()
        .expect_err("an answer that never comes must fail the call");
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_secs(2),
        "the call must end on its own deadline, waited {waited:?}"
    );
    let message = error.to_string();
    assert!(
        message.contains("did not answer within 200 ms"),
        "the failure must name the deadline, got {message}"
    );
    assert!(
        message.contains("killed by a signal"),
        "the failure must say the hung child was killed, got {message}"
    );
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message,
        "later calls must repeat the failure without touching the pipes"
    );

    let status = backend
        .shutdown()
        .expect("child cleanup must succeed")
        .expect("the hung child must already have been reaped");
    assert!(
        status.code().is_none(),
        "the hung child must have been killed rather than left to exit, got {status}"
    );
}

#[test]
fn the_child_path_variable_must_name_an_absolute_path() {
    let unset = configured_child(None).expect_err("an unset variable must be refused");
    assert!(
        unset.to_string().contains(CHILD_PATH_VAR),
        "the refusal must name the variable, got {unset}"
    );

    let relative = configured_child(Some("target/debug/acacia-play-child".into()))
        .expect_err("a relative path must be refused");
    let message = relative.to_string();
    assert!(
        message.contains(CHILD_PATH_VAR) && message.contains("absolute"),
        "the refusal must say what is wrong, got {message}"
    );

    let absolute = configured_child(Some("/workspace/acacia-play-child".into()))
        .expect("an absolute path must be accepted");
    assert_eq!(absolute, Path::new("/workspace/acacia-play-child"));
}

#[test]
fn the_compiled_play_child_moves_threads_answers_over_the_wire_and_is_reaped() {
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} is unset. Build the child and name it:\n\
         cargo build -p acacia-play-child\n\
         export {CHILD_PATH_VAR}=$CARGO_TARGET_DIR/debug/acacia-play-child"
    );
    let mut backend = IpcPlayBackend::from_env().expect("the compiled play child must spawn");
    let status = std::thread::spawn(move || {
        assert!(
            !backend.is_active(),
            "a freshly spawned child must report no session"
        );
        backend
            .set_viewport(sized(320, 240))
            .expect("the child must accept a viewport before entering play");
        assert!(
            !backend.scripts_loaded(),
            "a child with no session must report no scripts"
        );
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .expect("dropping the backend must reap the child")
    })
    .join()
    .expect("the IPC backend must move to another owner thread");
    assert!(
        status.success(),
        "the child must leave its loop cleanly on a shutdown request, got {status}"
    );
}

#[path = "ipc_backend/containment.rs"]
mod containment;
