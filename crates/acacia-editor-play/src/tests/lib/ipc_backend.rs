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

use crate::backend_contract::{WORLD_NAME, minimal_node, minimal_world};
use crate::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use crate::ipc_backend::{IpcPlayBackend, REQUEST_TIMEOUT};
use crate::{
    FrameDescriptor, LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput,
    PlayInputState, PlayLog, PlayModeBackend, PlayProgress, PlayRunMode, PlayStepResult,
    PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget, RenderedFrame, ScriptReloadMode,
    ScriptReloadResult, SharedFrameSlots,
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
        Request::InputStateSince { query } => format!("InputStateSince {query:?}"),
        Request::SendCommand {
            script,
            field,
            value,
        } => format!("SendCommand {script}.{field}={value}"),
        Request::Input(PlayInput::KeyLabels(labels)) => format!("Input key labels {labels:?}"),
        Request::Input(PlayInput::Keys(keys)) => format!("Input keys {}", keys.join("+")),
        Request::Input(PlayInput::Text(text)) => format!("Input text {text}"),
        Request::Input(PlayInput::Pointer { x, y, buttons }) => {
            format!("Input pointer {x},{y} {}", buttons.join("+"))
        }
        Request::Input(PlayInput::Scroll { x, y }) => format!("Input scroll {x},{y}"),
        Request::Input(PlayInput::MouseMotion { x, y }) => format!("Input motion {x},{y}"),
        Request::Input(PlayInput::Composition(step)) => format!("Input composition {step:?}"),
        Request::Input(PlayInput::Gamepad {
            pad,
            control,
            value,
        }) => format!("Input gamepad {pad} {control} {value:?}"),
        Request::Input(PlayInput::FreeCursor) => "Input free cursor".to_owned(),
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
        Request::DeleteNodes { ids } => format!("DeleteNodes {ids:?}"),
        Request::DuplicateNodes { ids } => format!("DuplicateNodes {ids:?}"),
        Request::ReloadScripts { project_root } => {
            format!("ReloadScripts {}", project_root.display())
        }
        Request::SetPresent { present } => format!(
            "SetPresent {}x{} @ {} generation {} at {}",
            present.descriptor.width(),
            present.descriptor.height(),
            present.scale,
            present.descriptor.generation(),
            present.ring_path.display()
        ),
        Request::ShareFrameSlots { descriptor } => {
            format!("ShareFrameSlots {}", descriptor.generation())
        }
        Request::SetRunMode { mode } => format!("SetRunMode {mode:?}"),
        Request::SnapshotSince { query } => format!("SnapshotSince {}", query.since),
        Request::CameraStatus => "CameraStatus".to_owned(),
        Request::Poll { world: None } => "Poll".to_owned(),
        Request::Poll { world: Some(query) } => format!("Poll since {}", query.since),
        Request::TargetFrameRate => "TargetFrameRate".to_owned(),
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
        | Request::SetPresent { .. }
        | Request::ShareFrameSlots { .. }
        | Request::SetRunMode { .. }
        | Request::SendCommand { .. }
        | Request::Input(_)
        | Request::ApplyNode { .. }
        | Request::DeleteNodes { .. } => Response::Ack(Ok(())),
        Request::DuplicateNodes { ids } => Response::NodeIds(Ok(ids.clone())),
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
        Request::SnapshotSince { query } => Response::WorldDiff(Ok(PlayWorldDiff {
            revision: query.since + 1,
            nodes: vec![minimal_node()],
            ..PlayWorldDiff::default()
        })),
        Request::CameraStatus => Response::CameraStatus(Some("Camera3D".to_owned())),
        Request::InputStateSince { query } => Response::InputDiff(Ok(crate::PlayInputDiff::whole(
            *query,
            PlayInputState::default(),
        ))),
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
        Request::Poll { .. } => Response::Progress(Ok(PlayProgress {
            frame: 30,
            logs: vec![PlayLog::info("polled")],
            ..PlayProgress::default()
        })),
        Request::TargetFrameRate => Response::FrameRate(Some(24)),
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
    assert!(
        backend
            .ui_canvas_snapshots()
            .expect("forwarded ui snapshots must answer")
            .is_empty()
    );
    let diff = backend
        .snapshot_since(PlayWorldQuery {
            since: 4,
            ..PlayWorldQuery::default()
        })
        .expect("a forwarded world diff must answer");
    assert_eq!(
        (diff.revision, diff.nodes.len()),
        (5, 1),
        "the world diff must be the one the child sent"
    );
    assert_eq!(backend.camera_status().as_deref(), Some("Camera3D"));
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
        .send_input(PlayInput::KeyLabels(vec![
            ("KeyW".into(), "Z".into()),
            ("Digit2".into(), "é".into()),
        ]))
        .expect("forwarded labels must be queued");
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
    backend
        .set_present(PresentTarget {
            ring_path: "/rings/game".into(),
            descriptor: FrameDescriptor::new(7, 64, 48).unwrap(),
            scale: 2.0,
        })
        .expect("a forwarded present target must be accepted");
    backend
        .set_run_mode(PlayRunMode::Running)
        .expect("a forwarded run mode must be accepted");
    let progress = backend.poll(None).expect("a forwarded poll must answer");
    assert_eq!(
        progress.frame, 30,
        "the progress must be the one the child sent"
    );
    assert_eq!(progress.logs.len(), 1, "the child's logs must come back");
    assert_eq!(backend.target_frame_rate(), Some(24));
    assert!(backend.is_active(), "a Flag(true) answer must read as true");
    assert!(
        !backend.scripts_loaded(),
        "a Flag(false) answer must read as false"
    );
    let ids = vec![minimal_node().id];
    backend
        .delete_nodes(&ids)
        .expect("a forwarded deletion must answer");
    assert_eq!(
        backend
            .duplicate_nodes(&ids)
            .expect("a forwarded duplication must answer"),
        ids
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
            "6 SnapshotSince 4",
            "7 CameraStatus",
            "8 InputState",
            "9 SendCommand Chess.move=e2e4",
            "- Input keys Space+ArrowLeft",
            "- Input key labels [(\"KeyW\", \"Z\"), (\"Digit2\", \"é\")]",
            "- Input text hello",
            "- Input pointer 4.5,8.25 LeftButton",
            "10 RenderFrame BackendContractWorld from /projects/demo at 64x32 to /frames/one.png",
            "11 BakeNavmesh 9 vertices 3 indices radius Some(0.5)",
            "12 ApplyNode ContractRoot",
            "13 ReloadScripts /projects/demo",
            "14 SetPresent 64x48 @ 2 generation 7 at /rings/game",
            "15 SetRunMode Running",
            "16 Poll",
            "17 TargetFrameRate",
            "18 IsActive",
            "19 ScriptsLoaded",
            "20 DeleteNodes [00000000-0000-0000-00c0-ffee00000002]",
            "21 DuplicateNodes [00000000-0000-0000-00c0-ffee00000002]",
            "22 Exit",
            "23 Shutdown",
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
fn frame_slots_are_refused_without_a_request_when_there_is_no_frame_channel() {
    let (mut backend, peer) = connect(answer_well);

    let refused = backend
        .share_frame_slots(SharedFrameSlots {
            descriptor: FrameDescriptor::new(4, 64, 48).unwrap(),
            memories: Vec::new(),
        })
        .expect_err("a proxy over a bare transport has no frame handle channel");

    assert!(
        matches!(refused, PlayError::FramesNotShared(_)),
        "the refusal must say the frames are not shared: {refused:?}"
    );
    drop(backend);
    assert_eq!(peer.conversation(), vec!["1 Shutdown"]);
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

#[path = "ipc_backend/child_process.rs"]
mod child_process;
#[path = "ipc_backend/containment.rs"]
mod containment;
