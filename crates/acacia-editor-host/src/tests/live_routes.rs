use super::*;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind,
    routes::{BuiltinRoute, LauncherRoute, PlayAction, TimelineScrubAction, api},
};

#[test]
fn build_player_pipeline_checks_project_state_instead_of_missing_its_route() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(EditorSession::new());
    let request = EditorHostRequest::new(api::PROJECT_BUILD).with_argument(
        "id",
        acacia_editor_protocol::EditorHostValue::String("linux-dev".into()),
    );
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &request);
    assert_eq!(
        response.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::State),
        "{response:?}"
    );
    assert!(response.error.unwrap().message.contains("No project"));
}

fn resolve_control_route_json(line: &str) -> Result<ControlRoute, String> {
    crate::initialize_editor_registry();
    let request = acacia_editor_protocol::decode_request(line).map_err(|error| error.to_string())?;
    resolve_control_route(&request).map_err(|error| error.to_string())
}

#[test]
fn registry_resolves_live_host_managed_and_missing_routes() {
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Session.Viewport.RenderFrame","arguments":{"width":320,"height":180}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::ViewportRenderFrame {
            width: Some(320),
            height: Some(180)
        }))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Session.GameView.RenderFrame","arguments":{"width":640,"height":360}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::GameViewRenderFrame {
            width: Some(640),
            height: Some(360)
        }))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.GameView.Play","arguments":{"action":"pause"}}"#),
        Ok(ControlRoute::Live(LiveArguments::GameViewPlay(PlayAction::Pause)))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Project.Scripts.Build","arguments":{}}"#),
        Ok(ControlRoute::Live(LiveArguments::BuildScripts))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Project.Build","arguments":{"target":"web"}}"#),
        Ok(ControlRoute::Live(LiveArguments::BuildPlayer(
            acacia_editor_protocol::build::PlayerBuildCall::Direct(_)
        )))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Project.Build","arguments":{"id":"linux-dev"}}"#),
        Ok(ControlRoute::Live(LiveArguments::BuildPlayer(
            acacia_editor_protocol::build::PlayerBuildCall::Pipeline(_)
        )))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Session.Scripting.ReloadScripts","arguments":{}}"#),
        Ok(ControlRoute::Live(LiveArguments::ReloadScripts))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Session.Snapshot","arguments":{}}"#),
        Ok(ControlRoute::Host(_))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Windows.Open","arguments":{"windowType":"Game.Inventory"}}"#
        ),
        Ok(ControlRoute::Managed)
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Session.Status","arguments":{}}"#),
        Ok(ControlRoute::Builtin(BuiltinRoute::Status))
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Session.Live.RenderFrame","arguments":{}}"#),
        Ok(ControlRoute::Missing)
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Project.Check","arguments":{}}"#),
        Ok(ControlRoute::Worker(spec)) if spec.api == api::PROJECT_CHECK
    ));
}

#[test]
fn a_bake_or_import_goes_to_a_worker_for_what_only_the_command_line_does() {
    let resolved = |api: &str, arguments: &str| {
        let line = format!(r#"{{"api":"{api}","arguments":{arguments}}}"#);
        resolve_control_route_json(&line).unwrap()
    };
    let bake = api::PROJECT_LIGHTING_BAKE;
    for arguments in ["{}", r#"{"profile":"fast.acaciadata"}"#, r#"{"scene":null}"#] {
        assert!(
            matches!(resolved(bake, arguments), ControlRoute::Live(_)),
            "{arguments}: the open world is the editor's"
        );
    }
    let scene = resolved(bake, r#"{"scene":"assets/room.acacia"}"#);
    assert!(matches!(scene, ControlRoute::Worker(spec) if spec.api == bake));

    let import = api::PROJECT_IMPORT;
    for arguments in [
        r#"{"paths":["assets/a.txt"]}"#,
        r#"{"paths":[]}"#,
        r#"{"paths":["assets/a.txt"],"force":true}"#,
    ] {
        assert!(
            matches!(resolved(import, arguments), ControlRoute::Host(_)),
            "{arguments}"
        );
    }
    for arguments in [
        "{}",
        r#"{"target":"web"}"#,
        r#"{"role":"server"}"#,
        r#"{"source":"pack.zip"}"#,
        r#"{"publishBaseline":true}"#,
        r#"{"importCacheRetry":"off"}"#,
        r#"{"paths":["assets/a.txt"],"target":"web"}"#,
    ] {
        let route = resolved(import, arguments);
        assert!(
            matches!(route, ControlRoute::Worker(spec) if spec.api == import),
            "{arguments}"
        );
    }
}

#[test]
fn a_start_of_an_editor_resolves_to_its_typed_host_binding() {
    crate::initialize_editor_registry();
    let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START);
    let ControlRoute::Host(spec) = resolve_control_route(&request).unwrap() else {
        panic!("a start must resolve as a host route");
    };
    assert_eq!(spec.route, Route::Launcher(LauncherRoute::LauncherLauncherStartEditor));
}

#[test]
fn visible_host_intercepts_preserve_canonical_request_validation() {
    crate::initialize_editor_registry();
    let host = acacia_editor::host::EditorHost::new();
    let request =
        EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE).with_argument("unknown", true.into());
    let spec = match resolve_control_route(&request).unwrap() {
        ControlRoute::Host(spec) => spec,
        _ => panic!("EnterPlayMode must resolve as a host route"),
    };

    let visible = host
        .validate_request_spec(spec, &request)
        .expect_err("visible interception must validate before dispatch");
    let headless = host.dispatch_spec(&mut EditorSession::new(), spec, &request);

    assert_eq!(visible, headless);
    assert_eq!(
        visible.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::InvalidArguments)
    );
}

#[test]
fn visible_host_dispatch_runs_undo_and_preserves_refresh_hints() {
    crate::initialize_editor_registry();
    let host = acacia_editor::host::EditorHost::new();
    let mut session = EditorSession::new();
    session.activate_tool("move");
    let request = EditorHostRequest::new(api::EDITOR_SESSION_UNDO_UNDO);
    let spec = match resolve_control_route(&request).unwrap() {
        ControlRoute::Host(spec) => spec,
        _ => panic!("Undo must resolve through the visible host adapter"),
    };

    let response = host.dispatch_spec(&mut session, spec, &request);

    assert!(response.is_success(), "{response:?}");
    assert_eq!(session.snapshot().active_tool.as_str(), "select");
    assert!(response.refresh_hints.iter().any(|hint| hint == "World"));
    assert!(response.refresh_hints.iter().any(|hint| hint == "Inspector"));
}

#[test]
fn registry_validates_live_arguments_before_dispatch() {
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.GameView.Play","arguments":{}}"#),
        Ok(ControlRoute::Live(LiveArguments::GameViewPlay(PlayAction::State)))
    ));
    assert!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.GameView.Play","arguments":{"action":"exit"}}"#)
            .is_err()
    );
    assert!(resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.GameView.SendText","arguments":{}}"#).is_err());
    assert!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.GameView.SendInput","arguments":{"keys":[1]}}"#)
            .is_err()
    );
    assert!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Session.Viewport.RenderFrame","arguments":{"bogus":1}}"#)
            .is_err()
    );
}

#[test]
fn registry_validates_the_arguments_of_managed_routes() {
    for arguments in [
        r#"{}"#,
        r#"{"windowType":3}"#,
        r#"{"windowType":"Game.Inventory","bogus":1}"#,
    ] {
        let line = format!(r#"{{"api":"Acacia.Editor.Window.Windows.Open","arguments":{arguments}}}"#);
        assert!(resolve_control_route_json(&line).is_err(), "{arguments}");
    }
}

#[test]
fn registry_validates_select_and_timeline_scrub_arguments() {
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Assets.Select","arguments":{"path":"assets/timelines/Intro.acaciadata"}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::SelectAsset(path)))
            if path == "assets/timelines/Intro.acaciadata"
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Timeline.Scrub","arguments":{"action":"begin","time":1.5}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::Begin { time }
        ))) if (time - 1.5).abs() < 1e-6
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Timeline.Scrub","arguments":{"action":"update","time":2.0}}"#
        ),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::Update { time }
        ))) if (time - 2.0).abs() < 1e-6
    ));
    assert!(matches!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.Timeline.Scrub","arguments":{"action":"end"}}"#),
        Ok(ControlRoute::Live(LiveArguments::TimelineScrub(
            TimelineScrubAction::End
        )))
    ));
    assert!(
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.Timeline.Scrub","arguments":{"action":"begin"}}"#)
            .is_err()
    );
    assert!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Timeline.Scrub","arguments":{"action":"end","time":1.0}}"#
        )
        .is_err()
    );
}

#[test]
fn live_control_decoder_rejects_incomplete_envelopes() {
    assert!(acacia_editor_protocol::decode_request(r#"{"api":"Acacia.Editor.Window.GameView.Play"}"#).is_err());
}

#[test]
fn live_asset_selection_preserves_refresh_hints_for_all_frontends() {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![acacia_editor::state::AssetEntry::new(
        "asset",
        "Notes",
        "text",
        "assets/notes.txt",
    )]);
    let mut session = EditorSession::from_state(state);
    let response = select_asset(&mut session, "assets/notes.txt");
    assert!(response.is_success(), "{response:?}");
    assert_eq!(session.snapshot().selected_asset_id, "asset");
    assert!(response.refresh_hints.iter().any(|hint| hint == "Inspector"));
    assert!(!select_asset(&mut session, "assets/missing.txt").is_success());
    assert_eq!(session.snapshot().selected_asset_id, "asset");
}

#[test]
fn game_input_routes_reject_input_outside_play_and_report_idle_state() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    assert!(!game_view_send_text(&mut session, "hello").is_success());
    assert!(!game_view_send_input(&mut session, &["Space".to_owned()]).is_success());
    let response = game_view_input_state(&session);
    assert!(response.is_success());
    let value = serde_json::to_value(response.value.unwrap()).unwrap();
    assert_eq!(value["active"], false);
    assert_eq!(value["pendingEvents"], 0);
}

#[path = "profiler_targets.rs"]
mod profiler_targets;

#[test]
fn a_worker_route_needs_an_open_project() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(EditorSession::new());
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    let request = EditorHostRequest::new(api::PROJECT_CLEAN).with_argument("id", "linux-dev".into());
    let response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &request);
    assert_eq!(
        response.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::State),
        "{response:?}"
    );
    assert!(response.error.unwrap().message.contains("No project"));
}
