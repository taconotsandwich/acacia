use std::collections::BTreeMap;

use acacia_editor_protocol::{
    EditorHostValue,
    routes::{
        LiveArguments, Route, RouteArgumentError, RouteKind, TimelineScrubAction, agentic_route_specs, api,
        job_start_value, route_spec, route_specs, validate_live_arguments,
    },
};
use acacia_scripting_tools::RouteScope;

/// The label a descriptor and `list` give each scope. An exhaustive match, so a
/// new scope has to name its label here.
fn scope_label(scope: RouteScope) -> &'static str {
    match scope {
        RouteScope::Project => "project",
        RouteScope::Launcher => "launcher",
        RouteScope::Session => "session",
        RouteScope::Window => "window",
    }
}

#[test]
fn every_route_describes_its_one_scope() {
    crate::initialize_editor_registry();
    for spec in route_specs().chain(agentic_route_specs()) {
        let EditorHostValue::Object(descriptor) = spec.descriptor() else {
            panic!("{}: a route descriptor must be an object", spec.api);
        };
        assert_eq!(
            descriptor.get("scope"),
            Some(&scope_label(spec.scope).into()),
            "{}",
            spec.api
        );
    }
    for (api, scope) in [
        (api::PROJECT_BUILD, RouteScope::Project),
        (api::LAUNCHER_PROJECTS_LIST, RouteScope::Launcher),
        (api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE, RouteScope::Session),
        (api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME, RouteScope::Session),
        (api::EDITOR_WINDOW_DOCK_SELECT_PANEL, RouteScope::Window),
    ] {
        assert_eq!(route_spec(api).unwrap().scope, scope, "{api}");
    }
}

#[test]
fn live_render_dimensions_are_an_all_or_none_pair() {
    crate::initialize_editor_registry();
    for api in [
        api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME,
        api::EDITOR_SESSION_GAME_VIEW_RENDER_FRAME,
    ] {
        let spec = route_spec(api).unwrap();
        let width_only = BTreeMap::from([("width".to_string(), EditorHostValue::I64(640))]);
        assert!(matches!(
            validate_live_arguments(spec, &width_only),
            Err(RouteArgumentError::RenderFrameDimensionsIncomplete)
        ));
        let height_only = BTreeMap::from([("height".to_string(), EditorHostValue::I64(360))]);
        assert!(matches!(
            validate_live_arguments(spec, &height_only),
            Err(RouteArgumentError::RenderFrameDimensionsIncomplete)
        ));

        for invalid in [0, 4097] {
            let dimensions = BTreeMap::from([
                ("width".to_string(), EditorHostValue::I64(invalid)),
                ("height".to_string(), EditorHostValue::I64(360)),
            ]);
            assert!(matches!(
                validate_live_arguments(spec, &dimensions),
                Err(RouteArgumentError::RenderFrameDimensionsOutOfRange)
            ));
        }

        let size = BTreeMap::from([
            ("width".to_string(), EditorHostValue::I64(640)),
            ("height".to_string(), EditorHostValue::I64(360)),
        ]);
        assert!(matches!(
            validate_live_arguments(spec, &size).unwrap(),
            LiveArguments::ViewportRenderFrame {
                width: Some(640),
                height: Some(360)
            } | LiveArguments::GameViewRenderFrame {
                width: Some(640),
                height: Some(360)
            }
        ));
    }
}

#[test]
fn a_live_render_without_dimensions_keeps_the_panel_size() {
    crate::initialize_editor_registry();
    let none = BTreeMap::new();
    assert_eq!(
        validate_live_arguments(route_spec(api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME).unwrap(), &none).unwrap(),
        LiveArguments::ViewportRenderFrame {
            width: None,
            height: None
        }
    );
    assert_eq!(
        validate_live_arguments(route_spec(api::EDITOR_SESSION_GAME_VIEW_RENDER_FRAME).unwrap(), &none).unwrap(),
        LiveArguments::GameViewRenderFrame {
            width: None,
            height: None
        }
    );
}

#[test]
fn a_timeline_scrub_time_is_finite_and_non_negative() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::EDITOR_WINDOW_TIMELINE_SCRUB).unwrap();
    let scrub = |time: f64| {
        let arguments = BTreeMap::from([
            ("action".to_string(), EditorHostValue::from("begin")),
            ("time".to_string(), EditorHostValue::F64(time)),
        ]);
        validate_live_arguments(spec, &arguments)
    };
    assert_eq!(
        scrub(2.5).unwrap(),
        LiveArguments::TimelineScrub(TimelineScrubAction::Begin { time: 2.5 })
    );
    assert_eq!(
        scrub(0.0).unwrap(),
        LiveArguments::TimelineScrub(TimelineScrubAction::Begin { time: 0.0 })
    );
    for time in [-1.0, f64::from(f32::MAX) * 2.0, f64::INFINITY, f64::NAN] {
        assert!(
            matches!(scrub(time), Err(RouteArgumentError::InvalidTimelineScrubTime)),
            "{time}"
        );
    }
}

#[test]
fn live_input_empty_string_releases_every_key() {
    crate::initialize_editor_registry();
    let spec = route_spec(api::EDITOR_WINDOW_GAME_VIEW_SEND_INPUT).unwrap();
    let arguments = BTreeMap::from([("keys".to_string(), EditorHostValue::String(String::new()))]);
    assert_eq!(
        validate_live_arguments(spec, &arguments).unwrap(),
        LiveArguments::GameViewSendInput(Vec::new())
    );
}

#[test]
fn command_value_metadata_matches_live_success_values() {
    crate::initialize_editor_registry();
    for (api, result) in [
        (
            api::EDITOR_WINDOW_GAME_VIEW_SEND_TEXT,
            "object { queuedText: string, playing: bool }",
        ),
        (
            api::EDITOR_WINDOW_GAME_VIEW_SEND_INPUT,
            "object { queuedKeys: list<string>, playing: bool }",
        ),
        (api::EDITOR_WINDOW_DOCK_SELECT_PANEL, "object { panel: string }"),
        (api::EDITOR_WINDOW_ASSETS_SELECT, "object { selected: string }"),
    ] {
        let spec = route_spec(api).unwrap();
        assert_eq!(spec.kind, RouteKind::CommandValue);
        assert_eq!(spec.result, result);
    }
}

#[test]
fn no_job_route_answers_with_a_number_for_its_job() {
    crate::initialize_editor_registry();
    for (job_id, expected) in [
        (None, EditorHostValue::Null),
        (Some("session:1".to_owned()), "session:1".into()),
    ] {
        let EditorHostValue::Object(value) = job_start_value(job_id, "started") else {
            panic!("a job route's result must be an object");
        };
        assert_eq!(value.len(), 2);
        assert_eq!(value.get("jobId"), Some(&expected));
        assert_eq!(value.get("message"), Some(&"started".into()));
    }
    for (api, result) in [
        (
            api::PROJECT_SCRIPTS_BUILD,
            "object { message: string, outputDir: string | null, scriptAssembly: string | null, \
             behaviors: list<string>, descriptorWarning: string | null }",
        ),
        (api::PROJECT_BUILD, "object BuildReport"),
        (
            api::PROJECT_LIGHTING_BAKE,
            "object { message: string, written: list<string>, warnings: list<string> }",
        ),
        (
            api::PROJECT_IMPORT,
            "object { assetIds: list<string> } | ImportReport | ImportModelReport",
        ),
        (
            api::LAUNCHER_EDITOR_START,
            "object { project: string, pid: u64, mode: string (live | headless), session: string | null, \
             socket: string | null }",
        ),
    ] {
        let spec = route_spec(api).unwrap();
        assert_eq!(spec.kind, RouteKind::Job, "{api}");
        assert_eq!(spec.result, result, "{api}");
    }
}

#[test]
fn atomic_batches_admit_session_queries_and_undoable_routes_only() {
    crate::initialize_editor_registry();
    for api in [
        api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
        api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        api::EDITOR_SESSION_NODE_ASSETS_CREATE_NODE_ASSET,
        api::EDITOR_SESSION_WORLD_NODES_GET_NODE,
        api::EDITOR_SESSION_STATUS,
    ] {
        assert!(route_spec(api).unwrap().rolls_back(), "{api}");
    }
    for api in [
        api::EDITOR_SESSION_SELECTION_SET,
        api::EDITOR_SESSION_WORLD_DOCUMENT_SAVE,
        api::EDITOR_SESSION_UNDO_UNDO,
        api::EDITOR_SESSION_UNDO_CLEAR,
        api::EDITOR_SESSION_ASSETS_DELETE,
        api::PROJECT_BUILD,
        api::PROJECT_IMPORT,
        api::LAUNCHER_PROJECTS_LIST,
        api::EDITOR_WINDOW_GAME_VIEW_INPUT_STATE,
        api::EDITOR_SESSION_JOBS_CANCEL,
        api::EDITOR_SESSION_CLOSE,
        api::PROJECT_JOBS_READ_ARTIFACT,
    ] {
        assert!(!route_spec(api).unwrap().rolls_back(), "{api}");
    }
    for spec in route_specs().filter(|spec| spec.rolls_back()) {
        assert_eq!(spec.scope, RouteScope::Session, "{}", spec.api);
    }
}

#[test]
fn every_route_is_marked_for_agents_but_the_undo_scopes_package_publish_and_focus() {
    crate::initialize_editor_registry();
    let unmarked: Vec<&str> = route_specs().filter(|spec| !spec.agent).map(|spec| spec.api).collect();
    assert_eq!(
        unmarked,
        [
            api::LAUNCHER_FOCUS,
            api::EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE,
            api::EDITOR_SESSION_UNDO_END_OPERATION_SCOPE,
            api::EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE,
            api::EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE,
            api::PROJECT_PACKAGES_PUBLISH,
        ]
    );
}

#[test]
fn only_the_built_in_tools_answer_off_the_session_thread() {
    crate::initialize_editor_registry();
    let off_thread: Vec<_> = route_specs()
        .chain(agentic_route_specs())
        .filter(|spec| spec.off_thread)
        .map(|spec| (spec.api, spec.scope, spec.kind))
        .collect();
    assert_eq!(
        off_thread,
        [
            (
                api::EDITOR_SESSION_JOBS_CANCEL,
                RouteScope::Session,
                RouteKind::CommandValue
            ),
            (api::PROJECT_JOBS_READ_ARTIFACT, RouteScope::Project, RouteKind::Query),
            (api::EDITOR_SESSION_STATUS, RouteScope::Session, RouteKind::Query),
            (api::EDITOR_SESSION_CLOSE, RouteScope::Session, RouteKind::CommandValue),
        ]
    );
    for spec in route_specs() {
        assert_eq!(matches!(spec.route, Route::Builtin(_)), spec.off_thread, "{}", spec.api);
    }
}

#[test]
fn the_marks_for_callers_and_threads_are_not_part_of_a_descriptor() {
    crate::initialize_editor_registry();
    for spec in route_specs() {
        let EditorHostValue::Object(descriptor) = spec.descriptor() else {
            panic!("{}: a route descriptor must be an object", spec.api);
        };
        for mark in ["agent", "offThread", "off_thread"] {
            assert!(!descriptor.contains_key(mark), "{}: {mark}", spec.api);
        }
    }
}
