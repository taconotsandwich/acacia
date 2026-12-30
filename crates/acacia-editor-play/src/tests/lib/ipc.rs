//! Frame-level cases for the IPC wire: every request and response variant must
//! survive one encode/decode round trip on a single line, with its payload
//! intact. The service loop that speaks these frames lives in the play child;
//! what is pinned here is the format both sides compile against.

use std::path::PathBuf;

use acacia_asset::RuntimeRole;
use acacia_node::{NodeFile, NodeRole, UnloadedComponent};

use crate::backend_contract::{ROOT_NODE_NAME, WORLD_NAME, minimal_node, minimal_world};
use crate::ipc::{Request, RequestEnvelope, Response, ResponseEnvelope, decode, encode};
use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayComposition, PlayCursor, PlayError, PlayGamepadValue, PlayInput,
    PlayInputState, PlayLaunchValue, PlayLog, PlayLogLevel, PlayProgress, PlayStepResult, PlayTextInput,
    PlayUICanvasSnapshot, PlayViewport, RenderedFrame, ScriptReloadResult,
};
use acacia_scripting_core::ScriptReloadMode;

const REQUEST_ID: u64 = 41;

/// Each error the trait can report, as a constructor so a case can build a fresh
/// instance for the wire and another to compare against.
const ERROR_CASES: [fn() -> PlayError; 9] = [
    || PlayError::NotActive,
    || PlayError::AlreadyActive,
    || PlayError::NativePluginNotBuilt {
        plugin: "ghost".to_owned(),
        role: RuntimeRole::Server,
        dylib: PathBuf::from("/game/plugins/ghost/target/debug/libghost.dylib"),
        crate_dir: PathBuf::from("/game/plugins/ghost"),
    },
    || PlayError::backend("the engine refused"),
    || PlayError::NativeScriptsNotBuilt {
        project_root: PathBuf::from("/game"),
        role: RuntimeRole::Server,
        reason: "project Play image is missing".to_owned(),
    },
    || PlayError::ScriptsNotBuilt {
        role: RuntimeRole::Server,
        scripts_dir: PathBuf::from("/game/builds/server/debug/scripts"),
    },
    || PlayError::WrongRole {
        game: RuntimeRole::Server,
        program: RuntimeRole::Client,
    },
    || PlayError::FramesNotShared("the slots are on another adapter".to_owned()),
    || PlayError::Undecodable {
        message: "node instance expansion failed: the packed node does not decode".to_owned(),
        load: failed_load(),
    },
];

/// Every response variant that carries a `Result`, so one loop can drive each
/// error through each of them.
const FALLIBLE_RESPONSES: [fn(PlayError) -> Response; 10] = [
    |error| Response::Ack(Err(error)),
    |error| Response::Entered {
        role: RuntimeRole::Client,
        result: Err(error),
    },
    |error| Response::Step(Err(error)),
    |error| Response::Snapshot(Err(error)),
    |error| Response::UICanvasSnapshots(Err(error)),
    |error| Response::InputState(Err(error)),
    |error| Response::RenderFrame(Err(error)),
    |error| Response::BakeNavMesh(Err(error)),
    |error| Response::ReloadScripts(Err(error)),
    |error| Response::NodeIds(Err(error)),
];

fn assert_single_line(frame: &str) {
    assert!(
        frame.ends_with('\n'),
        "a frame must end with its own newline, got {frame:?}"
    );
    assert_eq!(
        frame.matches('\n').count(),
        1,
        "a frame must occupy exactly one line, got {frame:?}"
    );
}

fn round_trip_request(request: Request) -> Request {
    let frame = encode(&RequestEnvelope::call(REQUEST_ID, request)).expect("a request must encode");
    assert_single_line(&frame);
    let decoded: RequestEnvelope = decode(&frame).expect("a request frame must decode");
    assert_eq!(decoded.id, Some(REQUEST_ID), "the request id must survive framing");
    decoded.request
}

#[test]
fn one_way_input_travels_without_an_id() {
    let input = PlayInput::Text("line one\nline two".to_owned());
    let frame = encode(&RequestEnvelope::oneway(Request::Input(input.clone()))).expect("a one-way request must encode");
    assert_single_line(&frame);
    let decoded: RequestEnvelope = decode(&frame).expect("a one-way frame must decode");
    assert_eq!(decoded.id, None, "a one-way message must carry no id");
    match decoded.request {
        Request::Input(decoded) => assert_eq!(decoded, input),
        other => panic!("expected an input message, got {other:?}"),
    }
}

fn round_trip_response(response: Response) -> Response {
    let frame = encode(&ResponseEnvelope::to(REQUEST_ID, response)).expect("a response must encode");
    assert_single_line(&frame);
    let decoded: ResponseEnvelope = decode(&frame).expect("a response frame must decode");
    assert_eq!(
        decoded.id,
        Some(REQUEST_ID),
        "the answered request id must survive framing"
    );
    decoded.response
}

fn assert_same_error(decoded: &PlayError, expected: &PlayError) {
    match (decoded, expected) {
        (PlayError::NotActive, PlayError::NotActive) | (PlayError::AlreadyActive, PlayError::AlreadyActive) => {}
        (PlayError::Backend(decoded), PlayError::Backend(expected)) => {
            assert_eq!(decoded, expected, "a backend message must survive framing");
        }
        (PlayError::FramesNotShared(decoded), PlayError::FramesNotShared(expected)) => {
            assert_eq!(decoded, expected, "a sharing refusal must survive framing");
        }
        (
            PlayError::Undecodable {
                message: decoded_message,
                load: decoded_load,
            },
            PlayError::Undecodable { message, load },
        ) => assert_eq!((decoded_message, decoded_load), (message, load)),
        (
            PlayError::NativeScriptsNotBuilt {
                project_root: decoded_root,
                role: decoded_role,
                reason: decoded_reason,
            },
            PlayError::NativeScriptsNotBuilt {
                project_root,
                role,
                reason,
            },
        ) => assert_eq!(
            (decoded_root, decoded_role, decoded_reason),
            (project_root, role, reason)
        ),
        (
            PlayError::ScriptsNotBuilt {
                role: decoded_role,
                scripts_dir: decoded_dir,
            },
            PlayError::ScriptsNotBuilt { role, scripts_dir },
        ) => assert_eq!((decoded_role, decoded_dir), (role, scripts_dir)),
        (
            PlayError::WrongRole {
                game: decoded_game,
                program: decoded_program,
            },
            PlayError::WrongRole { game, program },
        ) => assert_eq!((decoded_game, decoded_program), (game, program)),
        (
            PlayError::NativePluginNotBuilt {
                plugin: decoded_plugin,
                role: decoded_role,
                dylib: decoded_dylib,
                crate_dir: decoded_crate_dir,
            },
            PlayError::NativePluginNotBuilt {
                plugin,
                role,
                dylib,
                crate_dir,
            },
        ) => {
            assert_eq!(
                (decoded_plugin, decoded_role, decoded_dylib, decoded_crate_dir),
                (plugin, role, dylib, crate_dir),
                "an unbuilt-plugin refusal must survive framing whole: a host \
                 routes on it and then names the crate the user must build"
            );
        }
        _ => panic!("expected {expected:?} back from the wire, got {decoded:?}"),
    }
}

fn error_of(response: Response) -> PlayError {
    match response {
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
        other => panic!("expected a failed response, got {other:?}"),
    }
}

fn ui_snapshot() -> PlayUICanvasSnapshot {
    PlayUICanvasSnapshot {
        node_id: uuid::Uuid::from_u128(0x00c0_ffee_0000_0003),
        presentation: vec![0, 1, 127, 255],
    }
}

fn input_state() -> PlayInputState {
    PlayInputState {
        keyboard_down: vec!["Space".to_owned()],
        keyboard_held: vec!["A".to_owned(), "D".to_owned()],
        keyboard_up: vec!["Escape".to_owned()],
        keyboard_text: "hi".to_owned(),
        mouse_down: vec!["LeftButton".to_owned()],
        mouse_held: Vec::new(),
        mouse_up: vec!["RightButton".to_owned()],
        mouse_position: [12.5, 24.0],
        mouse_delta: [-1.5, 0.25],
        pending_events: 7,
        ..Default::default()
    }
}

#[test]
fn sizing_and_stepping_requests_round_trip() {
    let viewport = PlayViewport {
        width: 1920,
        height: 1080,
        scale_factor: 2.0,
        focused: false,
    };
    match round_trip_request(Request::SetViewport { viewport }) {
        Request::SetViewport { viewport: carried } => assert_eq!(carried, viewport),
        other => panic!("expected a viewport request, got {other:?}"),
    }

    match round_trip_request(Request::Step { frames: 12 }) {
        Request::Step { frames } => assert_eq!(frames, 12),
        other => panic!("expected a step request, got {other:?}"),
    }

    let descriptor = crate::FrameDescriptor::new(7, 64, 48).unwrap();
    match round_trip_request(Request::ShareFrameSlots { descriptor }) {
        Request::ShareFrameSlots { descriptor: carried } => assert_eq!(carried, descriptor),
        other => panic!("expected a frame slot request, got {other:?}"),
    }
}

#[test]
fn world_bearing_requests_round_trip() {
    let component = NodeRole::node_component_registration();
    let unloaded = [
        UnloadedComponent::left_out(&component),
        UnloadedComponent::refused(&component, "requires a package".to_owned()),
    ];
    match round_trip_request(Request::Enter {
        world: minimal_world(),
        project_root: "/projects/demo".into(),
        launch_values: vec![
            PlayLaunchValue::new("net.role", "client"),
            PlayLaunchValue::new("net.ticket", "a=b\n\"c\""),
        ],
        unloaded_components: unloaded.to_vec(),
    }) {
        Request::Enter {
            world,
            project_root,
            launch_values,
            unloaded_components,
        } => {
            assert_eq!(world, minimal_world(), "the world must survive framing");
            assert_eq!(world.header.name, WORLD_NAME);
            assert_eq!(project_root.as_os_str(), "/projects/demo");
            assert_eq!(
                launch_values,
                [
                    PlayLaunchValue::new("net.role", "client"),
                    PlayLaunchValue::new("net.ticket", "a=b\n\"c\""),
                ],
                "every launch value must arrive as it was given, in order"
            );
            assert_eq!(unloaded_components, unloaded);
        }
        other => panic!("expected an enter request, got {other:?}"),
    }

    match round_trip_request(Request::RenderFrame {
        world: minimal_world(),
        project_root: "/projects/demo".into(),
        width: 640,
        height: 360,
        output: "/tmp/frame.png".into(),
    }) {
        Request::RenderFrame {
            world,
            project_root,
            width,
            height,
            output,
        } => {
            assert_eq!(world, minimal_world());
            assert_eq!(project_root.as_os_str(), "/projects/demo");
            assert_eq!((width, height), (640, 360));
            assert_eq!(output.as_os_str(), "/tmp/frame.png");
        }
        other => panic!("expected a render request, got {other:?}"),
    }

    match round_trip_request(Request::ApplyNode {
        node: minimal_node(),
        edit: LiveNodeEdit::ComponentFields("Light".to_string()),
    }) {
        Request::ApplyNode { node, edit } => {
            assert_eq!(node, minimal_node(), "the node must survive framing");
            assert_eq!(edit, LiveNodeEdit::ComponentFields("Light".to_string()));
            assert_eq!(&*node.name, ROOT_NODE_NAME);
        }
        other => panic!("expected an apply-node request, got {other:?}"),
    }

    match round_trip_request(Request::ReloadScripts {
        project_root: "/projects/demo".into(),
    }) {
        Request::ReloadScripts { project_root } => {
            assert_eq!(project_root.as_os_str(), "/projects/demo");
        }
        other => panic!("expected a reload request, got {other:?}"),
    }
}

#[test]
fn injection_requests_round_trip() {
    match round_trip_request(Request::SendCommand {
        script: "EnemyAI".to_owned(),
        field: "NextMove".to_owned(),
        value: "e2e4".to_owned(),
    }) {
        Request::SendCommand { script, field, value } => assert_eq!(
            (script, field, value),
            ("EnemyAI".to_owned(), "NextMove".to_owned(), "e2e4".to_owned())
        ),
        other => panic!("expected a command request, got {other:?}"),
    }

    for input in [
        PlayInput::Keys(vec!["Space".to_owned(), "ArrowLeft".to_owned()]),
        PlayInput::Text("line one\nline two".to_owned()),
        PlayInput::Pointer {
            x: 10.5,
            y: -4.25,
            buttons: vec!["LeftButton".to_owned()],
        },
        PlayInput::Gamepad {
            pad: 100,
            control: "South".to_owned(),
            value: PlayGamepadValue::Button(true),
        },
        PlayInput::Gamepad {
            pad: 101,
            control: "LeftStickX".to_owned(),
            value: PlayGamepadValue::Axis(-0.75),
        },
        PlayInput::Scroll { x: 0.0, y: -1.5 },
        PlayInput::MouseMotion { x: 3.5, y: -2.0 },
        PlayInput::Composition(PlayComposition::Started),
        PlayInput::Composition(PlayComposition::Updated {
            text: "にほ".to_owned(),
            selection: Some((0, 3)),
        }),
        PlayInput::Composition(PlayComposition::Ended),
        PlayInput::FreeCursor,
    ] {
        match round_trip_request(Request::Input(input.clone())) {
            Request::Input(decoded) => assert_eq!(decoded, input),
            other => panic!("expected an input request, got {other:?}"),
        }
    }
}

#[test]
fn nav_mesh_bake_request_round_trips_geometry_and_parameters() {
    let params = NavBakeParams {
        cell_size: Some(0.25),
        cell_height: Some(0.125),
        agent_radius: Some(0.5),
        agent_height: Some(1.75),
        agent_step_height: Some(0.4),
        agent_max_slope_degrees: Some(45.0),
        two_sided_surfaces: Some(true),
    };

    match round_trip_request(Request::BakeNavMesh {
        vertices: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        indices: vec![0, 1, 2],
        params: params.clone(),
    }) {
        Request::BakeNavMesh {
            vertices,
            indices,
            params: decoded,
        } => {
            assert_eq!(vertices, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
            assert_eq!(indices, [0, 1, 2]);
            assert_eq!(decoded, params);
        }
        other => panic!("expected a bake request, got {other:?}"),
    }

    match round_trip_request(Request::BakeNavMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        params: NavBakeParams::default(),
    }) {
        Request::BakeNavMesh { params, .. } => assert_eq!(
            params,
            NavBakeParams::default(),
            "unset bake parameters must stay unset"
        ),
        other => panic!("expected a bake request, got {other:?}"),
    }
}

#[test]
fn argumentless_requests_round_trip_to_their_own_variant() {
    type RequestCase = (Request, fn(&Request) -> bool);
    let cases: [RequestCase; 8] = [
        (Request::Exit, |request| matches!(request, Request::Exit)),
        (Request::RefreshImports, |request| {
            matches!(request, Request::RefreshImports)
        }),
        (Request::Snapshot, |request| matches!(request, Request::Snapshot)),
        (Request::UICanvasSnapshots, |request| {
            matches!(request, Request::UICanvasSnapshots)
        }),
        (Request::InputState, |request| matches!(request, Request::InputState)),
        (Request::IsActive, |request| matches!(request, Request::IsActive)),
        (Request::ScriptsLoaded, |request| {
            matches!(request, Request::ScriptsLoaded)
        }),
        (Request::Shutdown, |request| matches!(request, Request::Shutdown)),
    ];

    for (request, is_expected) in cases {
        let label = format!("{request:?}");
        let decoded = round_trip_request(request);
        assert!(
            is_expected(&decoded),
            "{label} must decode back to itself, got {decoded:?}"
        );
    }
}

#[test]
fn every_error_round_trips_through_every_fallible_response() {
    for make_error in ERROR_CASES {
        for make_response in FALLIBLE_RESPONSES {
            let decoded = round_trip_response(make_response(make_error()));
            assert_same_error(&error_of(decoded), &make_error());
        }
    }
}

/// An imported asset a game failed to decode.
fn failed_load() -> crate::PlayFailedLoad {
    crate::PlayFailedLoad {
        asset_id: acacia_core::AssetId::from_stable_name("assets/ui/hud.html"),
        object_sha256: "ab".repeat(32),
        message: "the document does not decode".to_owned(),
    }
}

/// A value a game published for the games that start after it.
fn published_value() -> PlayLaunchValue {
    PlayLaunchValue::new("net.address", "127.0.0.1:4433")
}

#[test]
fn a_launch_value_is_formatted_without_its_value() {
    let text = format!("{:?}", PlayLaunchValue::new("net.ticket", "hunter2"));

    assert_eq!(text, "PlayLaunchValue { key: \"net.ticket\", .. }");
}

#[test]
fn an_entry_is_answered_with_the_role_of_the_program_that_made_it() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let entered = Response::Entered {
            role,
            result: Ok(PlayStepResult {
                frame: 7,
                ..PlayStepResult::default()
            }),
        };
        match round_trip_response(entered) {
            Response::Entered {
                role: decoded,
                result: Ok(result),
            } => assert_eq!((decoded, result.frame), (role, 7)),
            other => panic!("expected an entry, got {other:?}"),
        }
    }
}

#[test]
fn successful_ack_and_step_responses_round_trip() {
    match round_trip_response(Response::Ack(Ok(()))) {
        Response::Ack(Ok(())) => {}
        other => panic!("expected an acknowledged call, got {other:?}"),
    }

    let result = PlayStepResult {
        frame: 120,
        logs: vec![
            PlayLog::new(PlayLogLevel::Info, "entered", "play"),
            PlayLog::new(PlayLogLevel::Warn, "boot frame", "physics").with_frame(0),
            PlayLog::new(PlayLogLevel::Error, "script failed", "scripts")
                .with_frame(120)
                .with_stack_trace(Some("at Update() in Player.cs:42".into())),
        ],
        failed_loads: vec![failed_load()],
        published_values: vec![published_value()],
    };
    match round_trip_response(Response::Step(Ok(result))) {
        Response::Step(Ok(decoded)) => {
            assert_eq!(decoded.frame, 120);
            assert_eq!(
                decoded.failed_loads,
                [failed_load()],
                "what the frames failed to decode rides the step"
            );
            assert_eq!(
                decoded.published_values,
                [published_value()],
                "what the game published rides the step"
            );
            let levels: Vec<PlayLogLevel> = decoded.logs.iter().map(|log| log.level).collect();
            assert_eq!(levels, [PlayLogLevel::Info, PlayLogLevel::Warn, PlayLogLevel::Error]);
            assert_eq!(decoded.logs[0].frame, None);
            assert_eq!(decoded.logs[1].frame, Some(0));
            assert_eq!(decoded.logs[1].stack_trace, None);
            assert_eq!(decoded.logs[2].message, "script failed");
            assert_eq!(decoded.logs[2].source, "scripts");
            assert_eq!(decoded.logs[2].frame, Some(120));
            assert_eq!(
                decoded.logs[2].stack_trace.as_deref(),
                Some("at Update() in Player.cs:42")
            );
        }
        other => panic!("expected a step result, got {other:?}"),
    }
}

#[test]
fn snapshot_response_round_trips_a_node_file() {
    let mut world: NodeFile = minimal_world();
    let reference = acacia_node::SerializedReferenceEntry::new(7, vec![1, 2, 3, 4], Default::default()).unwrap();
    world.nodes[0].refs.insert(1, reference).unwrap();

    match round_trip_response(Response::Snapshot(Ok(world.clone()))) {
        Response::Snapshot(Ok(decoded)) => {
            assert_eq!(decoded, world, "a snapshot world must survive framing");
            assert_eq!(decoded.nodes.len(), 1);
            assert_eq!(&*decoded.nodes[0].name, ROOT_NODE_NAME);
        }
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

#[test]
fn observation_responses_round_trip() {
    match round_trip_response(Response::UICanvasSnapshots(Ok(vec![ui_snapshot()]))) {
        Response::UICanvasSnapshots(Ok(decoded)) => assert_eq!(decoded, [ui_snapshot()]),
        other => panic!("expected ui snapshots, got {other:?}"),
    }

    match round_trip_response(Response::UICanvasSnapshots(Ok(Vec::new()))) {
        Response::UICanvasSnapshots(Ok(decoded)) => assert!(decoded.is_empty()),
        other => panic!("expected ui snapshots, got {other:?}"),
    }

    match round_trip_response(Response::InputState(Ok(input_state()))) {
        Response::InputState(Ok(decoded)) => assert_eq!(decoded, input_state()),
        other => panic!("expected an input state, got {other:?}"),
    }

    let cursor = PlayCursor {
        visible: false,
        lock: acacia_core::CursorLockMode::Confined,
        icon: acacia_window::CursorIcon::Crosshair,
    };
    let progress = PlayProgress {
        cursor: Some(cursor),
        failed_loads: vec![failed_load()],
        published_values: vec![published_value()],
        ..PlayProgress::default()
    };
    match round_trip_response(Response::Progress(Ok(progress))) {
        Response::Progress(Ok(decoded)) => {
            assert_eq!(
                decoded.cursor,
                Some(cursor),
                "the game's whole cursor, shape and all, reaches the editor"
            );
            assert_eq!(
                decoded.failed_loads,
                [failed_load()],
                "what the loop failed to decode rides the poll"
            );
            assert_eq!(
                decoded.published_values,
                [published_value()],
                "what the game published rides the poll"
            );
        }
        other => panic!("expected progress, got {other:?}"),
    }

    let text_input = PlayTextInput {
        enabled: true,
        candidate_area: Some([0.25, 0.5, 0.125, 0.0625]),
    };
    let progress = PlayProgress {
        text_input: Some(text_input),
        ..PlayProgress::default()
    };
    match round_trip_response(Response::Progress(Ok(progress))) {
        Response::Progress(Ok(decoded)) => assert_eq!(
            decoded.text_input,
            Some(text_input),
            "whether the game takes text, and where it composes, reaches the editor"
        ),
        other => panic!("expected progress, got {other:?}"),
    }
}

#[test]
fn render_and_bake_responses_round_trip() {
    let frame = RenderedFrame {
        path: "/tmp/frame.png".into(),
        width: 640,
        height: 360,
        non_blank: true,
        mean_luma: 0.375,
        failed_loads: vec![failed_load()],
    };
    match round_trip_response(Response::RenderFrame(Ok(frame))) {
        Response::RenderFrame(Ok(decoded)) => {
            assert_eq!(decoded.path.as_os_str(), "/tmp/frame.png");
            assert_eq!((decoded.width, decoded.height), (640, 360));
            assert!(decoded.non_blank);
            assert_eq!(decoded.mean_luma, 0.375);
            assert_eq!(decoded.failed_loads, [failed_load()]);
        }
        other => panic!("expected a rendered frame, got {other:?}"),
    }

    let report = NavBakeReport {
        polygon_count: 9,
        vertex_count: 27,
        bounds_min: [-1.0, 0.0, -1.0],
        bounds_max: [1.0, 2.0, 1.0],
    };
    match round_trip_response(Response::BakeNavMesh(Ok(report.clone()))) {
        Response::BakeNavMesh(Ok(decoded)) => assert_eq!(decoded, report),
        other => panic!("expected a bake report, got {other:?}"),
    }
}

#[test]
fn reload_flag_shutdown_and_invalid_responses_round_trip() {
    for mode in [ScriptReloadMode::Patch, ScriptReloadMode::Full] {
        let result = ScriptReloadResult {
            mode,
            message: format!("reloaded via {mode:?}"),
        };
        match round_trip_response(Response::ReloadScripts(Ok(result.clone()))) {
            Response::ReloadScripts(Ok(decoded)) => assert_eq!(decoded, result),
            other => panic!("expected a reload result, got {other:?}"),
        }
    }

    for flag in [true, false] {
        match round_trip_response(Response::Flag(flag)) {
            Response::Flag(decoded) => assert_eq!(decoded, flag),
            other => panic!("expected a predicate answer, got {other:?}"),
        }
    }

    match round_trip_response(Response::ShutdownAck) {
        Response::ShutdownAck => {}
        other => panic!("expected a shutdown acknowledgement, got {other:?}"),
    }

    match round_trip_response(Response::Invalid("not a request".to_owned())) {
        Response::Invalid(message) => assert_eq!(message, "not a request"),
        other => panic!("expected an invalid-frame answer, got {other:?}"),
    }
}

#[test]
fn an_unanswerable_frame_reports_no_request_id() {
    let envelope = ResponseEnvelope::invalid("expected value at line 1 column 1");

    assert_eq!(envelope.id, None, "a frame that could not be read has no id to echo");
    let frame = encode(&envelope).expect("an invalid-frame answer must encode");
    assert_single_line(&frame);
    let decoded: ResponseEnvelope = decode(&frame).expect("an invalid-frame answer must decode");
    assert!(decoded.id.is_none());
    match decoded.response {
        Response::Invalid(message) => assert_eq!(message, "expected value at line 1 column 1"),
        other => panic!("expected an invalid-frame answer, got {other:?}"),
    }
}

#[test]
fn frames_that_are_not_messages_fail_to_decode() {
    for frame in ["", "   \n", "not json\n", "{}\n", "[1, 2, 3]\n", "null\n"] {
        assert!(
            decode::<RequestEnvelope>(frame).is_err(),
            "{frame:?} must not decode as a request"
        );
    }
}

#[test]
fn input_state_diffs_round_trip_over_the_play_wire() {
    let query = crate::PlayInputQuery { since: 17, trace: true };
    match round_trip_request(Request::InputStateSince { query }) {
        Request::InputStateSince { query: carried } => assert_eq!(carried, query),
        other => panic!("expected an input query, got {other:?}"),
    }
    let diff = crate::PlayInputDiff::whole(query, input_state());
    match round_trip_response(Response::InputDiff(Ok(diff.clone()))) {
        Response::InputDiff(Ok(carried)) => assert_eq!(carried, diff),
        other => panic!("expected an input diff, got {other:?}"),
    }
}
