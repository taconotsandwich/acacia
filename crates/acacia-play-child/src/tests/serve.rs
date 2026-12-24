//! Service-loop cases: every trait method must survive a full round trip
//! through `serve::run` over in-memory pipes. Input the loop cannot read is
//! covered in `input`, and the game's own loop in `play_loop`.

use std::io::Cursor;

use acacia_asset::RuntimeRole;
use acacia_editor_play::backend_contract::{ROOT_NODE_NAME, minimal_node, minimal_world};
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_editor_play::{
    FrameDescriptor, LiveNodeEdit, NavBakeParams, PlayError, PlayInput, PlayLaunchValue, PlayLogLevel, PlayModeBackend,
    PlayRunMode, PlayViewport, PlayWorldQuery, PlayWorldView, PresentTarget,
};
use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};
use acacia_node::{NodeRole, UnloadedComponent};
use acacia_scripting_core::ScriptReloadMode;

use crate::serve;

use super::{DefaultOnlyBackend, RecordingBackend};

mod answers;
mod input;

const PROJECT_ROOT: &str = "/projects/demo";

/// Frame `requests`, numbering them from one, and serve them all in a single
/// loop over in-memory pipes.
fn drive(requests: Vec<Request>, backend: &mut dyn PlayModeBackend) -> Vec<ResponseEnvelope> {
    let input: String = requests
        .into_iter()
        .enumerate()
        .map(|(index, request)| {
            ipc::encode(&RequestEnvelope::call(index as u64 + 1, request)).expect("a request must encode")
        })
        .collect();
    drive_lines(&input, backend)
}

/// Serve raw input, so a case can hand the loop something that is not a frame.
fn drive_lines(input: &str, backend: &mut dyn PlayModeBackend) -> Vec<ResponseEnvelope> {
    let mut output = Vec::new();
    serve::run(
        Cursor::new(input.as_bytes().to_vec()),
        &mut output,
        backend,
        RuntimeRole::Client,
        None,
    )
    .expect("the service loop must not fail on in-memory pipes");
    let output = String::from_utf8(output).expect("the loop must write utf-8 frames");
    output
        .lines()
        .map(|line| ipc::decode(line).expect("every answer must decode"))
        .collect()
}

fn expect_ack(response: &Response) {
    match response {
        Response::Ack(Ok(())) => {}
        other => panic!("expected an acknowledged call, got {other:?}"),
    }
}

fn expect_backend_error(response: &Response) -> String {
    let error = match response {
        Response::Ack(Err(error))
        | Response::Entered { result: Err(error), .. }
        | Response::Step(Err(error))
        | Response::Snapshot(Err(error))
        | Response::UICanvasSnapshots(Err(error))
        | Response::InputState(Err(error))
        | Response::NodeIds(Err(error))
        | Response::RenderFrame(Err(error))
        | Response::BakeNavMesh(Err(error))
        | Response::ReloadScripts(Err(error)) => error,
        other => panic!("expected a failed call, got {other:?}"),
    };
    match error {
        PlayError::Backend(message) => message.clone(),
        other => panic!("expected a backend error, got {other:?}"),
    }
}

/// One request per trait method, ending with the shutdown the
/// wire adds. The defaulted methods are here too: a dispatch that forgot one
/// would answer nothing at all.
fn every_method() -> Vec<Request> {
    vec![
        Request::SetViewport {
            viewport: PlayViewport {
                width: 1920,
                height: 1080,
                scale_factor: 2.0,
                focused: false,
            },
        },
        Request::Enter {
            world: minimal_world(),
            project_root: PROJECT_ROOT.into(),
            launch_values: vec![PlayLaunchValue::new("net.connect", "127.0.0.1:7777")],
            unloaded_components: vec![UnloadedComponent::left_out(&NodeRole::node_component_registration())],
        },
        Request::Step { frames: 3 },
        Request::Exit,
        Request::Snapshot,
        Request::UICanvasSnapshots,
        Request::SnapshotSince {
            query: PlayWorldQuery {
                since: 6,
                view: PlayWorldView {
                    inspect: Some(minimal_node().id),
                    ui_canvases: false,
                },
            },
        },
        Request::CameraStatus,
        Request::InputState,
        Request::SendCommand {
            script: "EnemyAI".to_owned(),
            field: "NextMove".to_owned(),
            value: "e2e4".to_owned(),
        },
        Request::Input(PlayInput::Keys(vec!["Space".to_owned(), "A".to_owned()])),
        Request::Input(PlayInput::Text("hello".to_owned())),
        Request::Input(PlayInput::Pointer {
            x: 12.5,
            y: -3.25,
            buttons: vec!["LeftButton".to_owned()],
        }),
        Request::RenderFrame {
            world: minimal_world(),
            project_root: PROJECT_ROOT.into(),
            width: 640,
            height: 360,
            output: "/tmp/frame.png".into(),
        },
        Request::BakeNavMesh {
            vertices: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            params: NavBakeParams {
                agent_radius: Some(0.5),
                ..NavBakeParams::default()
            },
        },
        Request::ApplyNode {
            node: minimal_node(),
            edit: LiveNodeEdit::ComponentFields("Light".to_string()),
        },
        Request::ReloadScripts {
            project_root: PROJECT_ROOT.into(),
        },
        Request::SetPresent {
            present: PresentTarget {
                ring_path: "/rings/demo".into(),
                descriptor: FrameDescriptor::new(4, 640, 360).unwrap(),
                scale: 1.5,
            },
        },
        Request::SetRunMode {
            mode: PlayRunMode::Paused,
        },
        Request::Poll { world: None },
        Request::TargetFrameRate,
        Request::IsActive,
        Request::ScriptsLoaded,
        Request::DeleteNodes {
            ids: vec![minimal_node().id],
        },
        Request::DuplicateNodes {
            ids: vec![minimal_node().id],
        },
        Request::RefreshImports,
        Request::Shutdown,
    ]
}

#[test]
fn every_method_reaches_the_backend_with_its_arguments() {
    let mut backend = RecordingBackend {
        active: true,
        ..RecordingBackend::default()
    };

    drive(every_method(), &mut backend);

    assert_eq!(
        backend.calls,
        [
            "set_viewport(1920, 1080, scale 2, focused false)",
            "enter(BackendContractWorld, 1 node(s), /projects/demo, without 1 component(s))",
            "step(3)",
            "exit()",
            "send_command(EnemyAI, NextMove, e2e4)",
            "send_input(Space+A)",
            "send_text(hello)",
            "send_pointer(12.5, -3.25, LeftButton)",
            "render_frame(BackendContractWorld, /projects/demo, 640x360, /tmp/frame.png)",
            "bake_nav_mesh(9 floats, 3 indices, radius Some(0.5))",
            "apply_node(ContractRoot, ComponentFields(\"Light\"))",
            "reload_scripts(/projects/demo)",
            "set_present(/rings/demo, generation 4, 640x360, scale 1.5)",
            "delete_nodes([00000000-0000-0000-00c0-ffee00000002])",
            "duplicate_nodes([00000000-0000-0000-00c0-ffee00000002])",
            "refresh_imports()",
        ],
        "every mutating call must arrive once, in order, with its arguments"
    );
}

#[test]
fn every_method_answers_on_the_wire_with_its_result() {
    let mut backend = RecordingBackend {
        active: true,
        scripts_loaded: false,
        frame_rate: Some(24),
        ..RecordingBackend::default()
    };

    let envelopes = drive(every_method(), &mut backend);

    assert_eq!(envelopes.len(), 27, "one answer per request, shutdown included");
    for (index, envelope) in envelopes.iter().enumerate() {
        assert_eq!(
            envelope.id,
            Some(index as u64 + 1),
            "answer {index} must echo the id of the request it answers"
        );
    }

    let answers: Vec<Response> = envelopes.into_iter().map(|envelope| envelope.response).collect();

    expect_ack(&answers[0]);
    match &answers[1] {
        Response::Entered {
            role: RuntimeRole::Client,
            result: Ok(result),
        } => {
            assert_eq!(result.frame, 0);
            assert_eq!(result.logs.len(), 1);
            assert_eq!(result.logs[0].message, "entered");
            assert_eq!(
                result.published_values,
                [PlayLaunchValue::new("net.connect", "127.0.0.1:7777")],
                "the values the game was given must arrive, and those it publishes come back"
            );
        }
        other => panic!("expected the enter result, got {other:?}"),
    }
    match &answers[2] {
        Response::Step(Ok(result)) => assert_eq!(result.frame, 30),
        other => panic!("expected the step result, got {other:?}"),
    }
    expect_ack(&answers[3]);
    match &answers[4] {
        Response::Snapshot(Ok(world)) => {
            assert_eq!(*world, minimal_world(), "a world must survive the wire");
            assert_eq!(&*world.nodes[0].name, ROOT_NODE_NAME);
        }
        other => panic!("expected a snapshot, got {other:?}"),
    }
    match &answers[5] {
        Response::UICanvasSnapshots(Ok(canvases)) => {
            assert_eq!(canvases.len(), 1);
            assert_eq!(canvases[0].node_id, minimal_node().id);
            assert_eq!(canvases[0].presentation, [0, 1, 127, 255]);
        }
        other => panic!("expected ui snapshots, got {other:?}"),
    }
    match &answers[6] {
        Response::WorldDiff(Ok(diff)) => {
            assert_eq!(diff.revision, 7, "the diff must answer the revision asked");
            assert_eq!(diff.removed, [minimal_node().id], "the view must arrive");
            assert_eq!(&*diff.nodes[0].name, ROOT_NODE_NAME);
        }
        other => panic!("expected a world diff, got {other:?}"),
    }
    match &answers[7] {
        Response::CameraStatus(status) => {
            assert_eq!(status.as_deref(), Some("Camera3D | priority 4"));
        }
        other => panic!("expected a camera status, got {other:?}"),
    }
    match &answers[8] {
        Response::InputState(Ok(state)) => {
            assert_eq!(state.keyboard_text, "typed");
            assert_eq!(state.pending_events, 9);
        }
        other => panic!("expected an input state, got {other:?}"),
    }
    for answer in &answers[9..13] {
        expect_ack(answer);
    }
    match &answers[13] {
        Response::RenderFrame(Ok(frame)) => {
            assert_eq!(frame.path.as_os_str(), "/tmp/frame.png");
            assert_eq!((frame.width, frame.height), (640, 360));
            assert!(frame.non_blank);
            assert_eq!(frame.mean_luma, 0.5);
        }
        other => panic!("expected a rendered frame, got {other:?}"),
    }
    match &answers[14] {
        Response::BakeNavMesh(Ok(report)) => {
            assert_eq!(report.polygon_count, 1);
            assert_eq!(report.vertex_count, 3);
            assert_eq!(report.bounds_min, [-1.0, -2.0, -3.0]);
            assert_eq!(report.bounds_max, [1.0, 2.0, 3.0]);
        }
        other => panic!("expected a bake report, got {other:?}"),
    }
    expect_ack(&answers[15]);
    match &answers[16] {
        Response::ReloadScripts(Ok(result)) => {
            assert_eq!(result.mode, ScriptReloadMode::Patch);
            assert_eq!(result.message, "patched from /projects/demo");
        }
        other => panic!("expected a reload result, got {other:?}"),
    }
    expect_ack(&answers[17]);
    expect_ack(&answers[18]);
    match &answers[19] {
        Response::Progress(Ok(progress)) => {
            assert_eq!(progress.frame, 30, "the frame the last step reached");
            assert!(progress.logs.is_empty());
            assert_eq!(progress.runtime_error, None);
            assert!(progress.world.is_none(), "a poll that asked for no world");
            assert!(
                progress.camera_status.is_some(),
                "a first poll reports the camera status"
            );
        }
        other => panic!("expected the progress since the last poll, got {other:?}"),
    }
    match &answers[20] {
        Response::FrameRate(rate) => assert_eq!(*rate, Some(24)),
        other => panic!("expected the target frame rate, got {other:?}"),
    }
    match (&answers[21], &answers[22]) {
        (Response::Flag(active), Response::Flag(scripts_loaded)) => {
            assert!(*active, "is_active must report the backend's own state");
            assert!(!*scripts_loaded, "scripts_loaded must be reported apart");
        }
        other => panic!("expected the two predicates, got {other:?}"),
    }
    expect_ack(&answers[23]);
    match &answers[24] {
        Response::NodeIds(Ok(ids)) => assert_eq!(ids.as_slice(), &[minimal_node().id]),
        other => panic!("expected copied node ids, got {other:?}"),
    }
    expect_ack(&answers[25]);
    match &answers[26] {
        Response::ShutdownAck => {}
        other => panic!("expected a shutdown acknowledgement, got {other:?}"),
    }
}

#[test]
fn defaulted_methods_cross_the_wire_as_their_default_bodies() {
    let mut backend = DefaultOnlyBackend;

    let envelopes = drive(
        vec![
            Request::UICanvasSnapshots,
            Request::InputState,
            Request::SendCommand {
                script: "S".to_owned(),
                field: "F".to_owned(),
                value: "V".to_owned(),
            },
            Request::Input(PlayInput::Keys(Vec::new())),
            Request::Input(PlayInput::Text(String::new())),
            Request::Input(PlayInput::Pointer {
                x: 0.0,
                y: 0.0,
                buttons: Vec::new(),
            }),
            Request::RenderFrame {
                world: minimal_world(),
                project_root: PROJECT_ROOT.into(),
                width: 1,
                height: 1,
                output: "/tmp/frame.png".into(),
            },
            Request::BakeNavMesh {
                vertices: Vec::new(),
                indices: Vec::new(),
                params: NavBakeParams::default(),
            },
            Request::ApplyNode {
                node: minimal_node(),
                edit: LiveNodeEdit::Active,
            },
            Request::ReloadScripts {
                project_root: PROJECT_ROOT.into(),
            },
            Request::SetPresent {
                present: PresentTarget {
                    ring_path: "/rings/demo".into(),
                    descriptor: FrameDescriptor::new(1, 1, 1).unwrap(),
                    scale: 1.0,
                },
            },
            Request::TargetFrameRate,
            Request::SnapshotSince {
                query: PlayWorldQuery::default(),
            },
            Request::CameraStatus,
            Request::DeleteNodes {
                ids: vec![minimal_node().id],
            },
            Request::DuplicateNodes {
                ids: vec![minimal_node().id],
            },
            Request::RefreshImports,
        ],
        &mut backend,
    );

    let answers: Vec<Response> = envelopes.into_iter().map(|envelope| envelope.response).collect();

    assert_eq!(answers.len(), 17, "every defaulted method must be answered");
    match &answers[0] {
        Response::UICanvasSnapshots(Ok(canvases)) => {
            assert!(canvases.is_empty(), "the defaulted canvas list is empty, not an error")
        }
        other => panic!("expected an empty canvas list, got {other:?}"),
    }
    match &answers[11] {
        Response::FrameRate(rate) => assert_eq!(*rate, None, "no rate unless the game names one"),
        other => panic!("expected no target frame rate, got {other:?}"),
    }
    match &answers[12] {
        Response::WorldDiff(Err(PlayError::AlreadyActive)) => {}
        other => panic!("the defaulted diff is the snapshot's answer, got {other:?}"),
    }
    match &answers[13] {
        Response::CameraStatus(None) => {}
        other => panic!("expected no camera status, got {other:?}"),
    }
    for answer in answers[1..11].iter().chain(&answers[14..]) {
        let message = expect_backend_error(answer);
        assert!(
            message.contains("this play backend does not"),
            "a defaulted body must report its own refusal, got {message:?}"
        );
    }
}

#[test]
fn frame_slots_are_refused_on_the_wire_by_a_child_without_a_frame_channel() {
    let mut backend = RecordingBackend {
        active: true,
        ..RecordingBackend::default()
    };

    let envelopes = drive(
        vec![
            Request::ShareFrameSlots {
                descriptor: FrameDescriptor::new(3, 64, 48).unwrap(),
            },
            Request::IsActive,
        ],
        &mut backend,
    );

    match &envelopes[0].response {
        Response::Ack(Err(PlayError::FramesNotShared(message))) => assert!(
            message.contains("no frame handle channel"),
            "the refusal must say why the slots cannot arrive, got {message:?}"
        ),
        other => panic!("expected a sharing refusal, got {other:?}"),
    }
    match &envelopes[1].response {
        Response::Flag(active) => assert!(*active, "the loop must keep serving"),
        other => panic!("expected the active flag, got {other:?}"),
    }
    assert!(
        backend.calls.is_empty(),
        "no slots reached the backend, so it must not be asked to use them: {:?}",
        backend.calls
    );
}

/// Frame `envelopes` as they are, one-way messages included.
fn frames(envelopes: Vec<RequestEnvelope>) -> String {
    envelopes
        .iter()
        .map(|envelope| ipc::encode(envelope).expect("a request must encode"))
        .collect()
}

#[test]
fn one_way_input_is_never_answered_and_reaches_the_backend_in_order() {
    let mut backend = RecordingBackend {
        active: true,
        ..RecordingBackend::default()
    };
    let input = frames(vec![
        RequestEnvelope::oneway(Request::Input(PlayInput::Keys(vec!["A".to_owned()]))),
        RequestEnvelope::oneway(Request::Input(PlayInput::Text("hi".to_owned()))),
        RequestEnvelope::call(1, Request::Step { frames: 1 }),
        RequestEnvelope::oneway(Request::Input(PlayInput::Pointer {
            x: 1.0,
            y: 2.0,
            buttons: Vec::new(),
        })),
        RequestEnvelope::call(2, Request::IsActive),
    ]);

    let envelopes = drive_lines(&input, &mut backend);

    let ids: Vec<Option<u64>> = envelopes.iter().map(|envelope| envelope.id).collect();
    assert_eq!(ids, [Some(1), Some(2)], "only the calls may be answered");
    assert_eq!(
        backend.calls,
        ["send_input(A)", "send_text(hi)", "step(1)", "send_pointer(1, 2, )"],
        "inputs must reach the backend in order, before the step behind them"
    );
}

#[test]
fn a_refused_one_way_input_is_reported_by_the_next_answer_with_logs() {
    let mut backend = RecordingBackend {
        refuse_input: true,
        ..RecordingBackend::default()
    };
    let input = frames(vec![
        RequestEnvelope::oneway(Request::Input(PlayInput::Text("hi".to_owned()))),
        RequestEnvelope::call(1, Request::IsActive),
        RequestEnvelope::call(
            2,
            Request::Enter {
                world: minimal_world(),
                project_root: PROJECT_ROOT.into(),
                launch_values: Vec::new(),
                unloaded_components: Vec::new(),
            },
        ),
        RequestEnvelope::call(3, Request::Step { frames: 1 }),
    ]);

    let envelopes = drive_lines(&input, &mut backend);

    assert_eq!(envelopes.len(), 3, "the refused input must not be answered");
    match &envelopes[1].response {
        Response::Entered { result: Ok(result), .. } => {
            let logs: Vec<(PlayLogLevel, &str)> = result
                .logs
                .iter()
                .map(|log| (log.level, log.message.as_str()))
                .collect();
            assert_eq!(
                logs,
                [
                    (PlayLogLevel::Warn, "this session takes no input"),
                    (PlayLogLevel::Info, "entered"),
                ],
                "the refusal must come first, as it happened first"
            );
        }
        other => panic!("expected the enter result, got {other:?}"),
    }
    match &envelopes[2].response {
        Response::Step(Ok(result)) => assert!(
            result.logs.is_empty(),
            "a refusal is reported once, got {:?}",
            result.logs
        ),
        other => panic!("expected the step result, got {other:?}"),
    }
}

#[test]
fn shutdown_is_acknowledged_and_stops_the_loop() {
    let mut backend = RecordingBackend::default();

    let envelopes = drive(
        vec![
            Request::Step { frames: 1 },
            Request::Shutdown,
            Request::Step { frames: 2 },
        ],
        &mut backend,
    );

    assert_eq!(envelopes.len(), 2, "nothing after shutdown may be answered");
    match &envelopes[1].response {
        Response::ShutdownAck => {}
        other => panic!("expected a shutdown acknowledgement, got {other:?}"),
    }
    assert_eq!(
        backend.calls,
        ["step(1)"],
        "a request after shutdown must never reach the backend"
    );
}

#[test]
fn a_backend_without_inspection_says_so_over_the_wire() {
    let envelopes = drive(
        vec![
            Request::InspectionSession,
            Request::Inspect {
                request: InspectionRequest {
                    session: PlaySessionId::fresh(),
                    domain: "fixture".to_owned(),
                    query: Vec::new(),
                },
            },
        ],
        &mut DefaultOnlyBackend,
    );

    assert_eq!(envelopes.len(), 2, "both calls must be answered");
    assert!(
        matches!(envelopes[0].response, Response::InspectionSession(None)),
        "no session must be reported, got {:?}",
        envelopes[0].response
    );
    assert!(
        matches!(
            envelopes[1].response,
            Response::Inspection(Err(InspectionUnavailable::Unsupported))
        ),
        "the request must be refused, got {:?}",
        envelopes[1].response
    );
}
