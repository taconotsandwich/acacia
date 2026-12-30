use super::*;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind,
    routes::{BuiltinRoute, PlayAction, TimelineScrubAction, api},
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
        resolve_control_route_json(r#"{"api":"Acacia.Editor.Window.Commands.GetRegisteredCommands","arguments":{}}"#),
        Ok(ControlRoute::Commands(
            ManagedEditorRoute::CommandsGetRegisteredCommands
        ))
    ));
    assert!(matches!(
        resolve_control_route_json(
            r#"{"api":"Acacia.Editor.Window.Commands.Execute","arguments":{"commandId":"menu:Test/Run"}}"#
        ),
        Ok(ControlRoute::Commands(ManagedEditorRoute::CommandsExecute))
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
fn a_start_of_an_editor_resolves_to_no_route_of_this_editor() {
    crate::initialize_editor_registry();
    let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START);
    assert!(matches!(resolve_control_route(&request), Ok(ControlRoute::Missing)));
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

fn stub_thumbnail_world(_instance_path: &str, _bounds: Option<([f32; 3], [f32; 3])>) -> acacia_node::NodeFile {
    acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "Thumb".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(acacia_node::TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn model_services_with_view(thumb_view: crate::test_support::world_view::TestWorldView) -> std::rc::Rc<EditorServices> {
    use crate::editor_services::EditorServiceInputs;
    use crate::test_support::world_view::TestWorldView;
    use acacia_editor::state::{AssetEntry, EditorState};
    use std::{cell::RefCell, rc::Rc};

    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.set_project("Models", "/tmp/models-project", "Loaded");
    state.set_assets(vec![
        AssetEntry::new("model-1", "hero.glb", "acacia.asset.model", "assets/hero.glb")
            .with_import_action_sha256("fp-model-1"),
        AssetEntry::new(
            "model-1-node",
            "hero",
            "acacia.node.nodeasset",
            "assets/hero.glb#node.acacia",
        ),
        AssetEntry::new("note-1", "notes.txt", "text", "assets/notes.txt"),
    ]);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(EditorSession::from_state(state))),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(thumb_view),
            }),
            logs,
        })
        .expect("services"),
    );
    services.background().set_model_thumbnail_world(stub_thumbnail_world);
    services
}

#[test]
fn live_asset_preview_finishes_model_thumbnail_synchronously_and_caches_it() {
    use crate::test_support::world_view::TestWorldView;
    use base64::Engine as _;

    let mut thumb_view = TestWorldView::new(16, 12);
    thumb_view.loaded_bounds = Some(([-1.0; 3], [1.0; 3]));
    thumb_view.capture_color = [10, 200, 30, 255];
    let services = model_services_with_view(thumb_view);
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };

    assert!(!services.thumbnails().has_render("model-1", "fp-model-1"));
    let request = EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_GET_PREVIEW).with_argument("id", "model-1".into());
    let response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &request);
    assert!(response.is_success(), "{response:?}");
    let value = serde_json::to_value(response.value.unwrap()).unwrap();
    assert_eq!(value["asset"], "model-1");
    assert_eq!(value["width"], 0);
    assert_eq!(value["height"], 0);
    assert_eq!(value["image"]["width"], 16);
    assert_eq!(value["image"]["height"], 12);
    let pixels = base64::engine::general_purpose::STANDARD
        .decode(value["image"]["pixelsBase64"].as_str().unwrap())
        .unwrap();
    assert_eq!(pixels.len(), 16 * 12 * 4);
    assert_eq!(&pixels[..4], &[10, 200, 30, 255]);
    assert!(
        services.thumbnails().has_render("model-1", "fp-model-1"),
        "synchronous model thumbnail must populate ThumbnailCache"
    );

    // Non-renderable asset returns 0x0 and null image.
    let text_req = EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_GET_PREVIEW).with_argument("id", "note-1".into());
    let text_resp = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &text_req);
    assert!(text_resp.is_success(), "{text_resp:?}");
    let text_val = serde_json::to_value(text_resp.value.unwrap()).unwrap();
    assert_eq!(text_val["width"], 0);
    assert_eq!(text_val["height"], 0);
    assert!(text_val["image"].is_null());

    // A model with no hydrated mesh bounds returns null image (truly no thumbnail).
    let no_mesh_view = TestWorldView::new(16, 12);
    let no_mesh_services = model_services_with_view(no_mesh_view);
    let no_mesh = no_mesh_services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &request);
    assert!(no_mesh.is_success(), "{no_mesh:?}");
    assert!(serde_json::to_value(no_mesh.value.unwrap()).unwrap()["image"].is_null());

    // An unavailable GPU renderer must fail instead of returning null for a pending model thumbnail.
    use crate::world_view::WorldView as _;
    let mut unavailable_view = TestWorldView::new(16, 12);
    unavailable_view.apply_device_loss(true);
    let unavailable_services = model_services_with_view(unavailable_view);
    let failed = unavailable_services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &request);
    assert_eq!(
        failed.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::State),
        "{failed:?}"
    );
}

#[test]
fn set_element_image_live_route_validates_records_and_replays_rgba8_and_clear() {
    use crate::presentation::{
        EditorDomForward, EditorDomForwarder, EditorDomOp, EditorDomProxy, PresentationEndpoint, PresentationPayload,
        PresentationUIEvent, apply_editor_dom_ops,
    };
    use acacia_core::Entity;
    use acacia_ecs::World;
    use acacia_events::entity_to_u64;
    use acacia_ui_api::{UICommandError, UIDocumentInstanceId};
    use acacia_ui_mount::test_support::dynamic_image_source_count;
    use acacia_ui_mount::{MountedUIInstance, UIDocumentStore, UIElementImages};
    use base64::Engine as _;
    use std::any::Any;
    use std::rc::Rc;
    use std::sync::Arc;

    struct ProxyEndpoint(EditorDomProxy);
    impl PresentationEndpoint for ProxyEndpoint {
        fn bind(&self) -> Box<dyn Any> {
            Box::new(())
        }
        fn receive(&self, payload: PresentationPayload) {
            self.0.receive(*payload.downcast::<EditorDomForward>().unwrap());
        }
        fn take(&self) -> Vec<EditorDomOp> {
            self.0.take_recorded()
        }
        fn presents(&self, canvas: Entity) -> bool {
            self.0.presents(canvas)
        }
        fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
            self.0.document_instance(canvas)
        }
        fn root(&self, canvas: Entity) -> Option<Entity> {
            self.0.root(canvas)
        }
        fn get_element(&self, canvas: Entity, element: Entity) -> bool {
            self.0.get_element(canvas, element)
        }
        fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
            self.0.get_element_by_id(canvas, id)
        }
        fn record_op(&self, op: EditorDomOp) -> Result<(), UICommandError> {
            self.0.record(op)
        }
        fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent> {
            self.0
                .take_event_wire(canvas)
                .into_iter()
                .map(|event| PresentationUIEvent {
                    frame: event.frame,
                    sequence: event.sequence,
                    wire: event.wire,
                })
                .collect()
        }
    }

    crate::initialize_editor_registry();
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let canvas = world.spawn();
    let doc = Arc::new(acacia_editor_test_support::ui_documents::document(
        r#"<!DOCTYPE html><html><body><img id="thumb" /></body></html>"#,
    ));
    let instance = MountedUIInstance::mount(&mut world, canvas, doc, None);
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);

    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());
    let thumb = proxy.get_element_by_id(canvas, "thumb").unwrap();

    let services = crate::editor_services::fixture::services_for_session(EditorSession::new());
    services
        .presentation()
        .set_endpoint(Some(Rc::new(ProxyEndpoint(proxy))));
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };

    let pixels = [255_u8, 128, 64, 255, 10, 20, 30, 255];
    let set_request = EditorHostRequest::new(api::EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE)
        .with_argument("canvas", entity_to_u64(canvas).into())
        .with_argument("element", entity_to_u64(thumb).into())
        .with_argument(
            "image",
            EditorHostValue::from_json(serde_json::json!({
                "width": 2,
                "height": 1,
                "pixelsBase64": base64::engine::general_purpose::STANDARD.encode(pixels),
            })),
        );
    let response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &set_request);
    assert!(response.is_success(), "{response:?}");

    apply_editor_dom_ops(&mut world, &services.presentation().take());
    {
        let images = world.resource::<UIElementImages>();
        let (w, h, stored, _) = images.rgba8(canvas, thumb).unwrap();
        assert_eq!((w, h, stored), (2, 1, &pixels[..]));
    }
    assert_eq!(dynamic_image_source_count(&world), 1);

    // Clear with image: null.
    let clear_request = EditorHostRequest::new(api::EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE)
        .with_argument("canvas", entity_to_u64(canvas).into())
        .with_argument("element", entity_to_u64(thumb).into())
        .with_argument("image", EditorHostValue::Null);
    let clear_response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &clear_request);
    assert!(clear_response.is_success(), "{clear_response:?}");
    apply_editor_dom_ops(&mut world, &services.presentation().take());
    assert!(world.resource::<UIElementImages>().rgba8(canvas, thumb).is_none());
    assert_eq!(dynamic_image_source_count(&world), 0);

    // Reject sizes above the shared edge/byte limits, bad base64, and byte-length mismatches.
    let short_pixels = base64::engine::general_purpose::STANDARD.encode([0_u8; 4]);
    for bad_image in [
        serde_json::json!({ "width": 4097, "height": 1, "pixelsBase64": "AAAA" }),
        serde_json::json!({ "width": 2048, "height": 2048, "pixelsBase64": "AAAA" }),
        serde_json::json!({ "width": 1, "height": 1, "pixelsBase64": "!!!not-base64!!!" }),
        serde_json::json!({ "width": 2, "height": 1, "pixelsBase64": short_pixels }),
    ] {
        let bad_request = EditorHostRequest::new(api::EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE)
            .with_argument("canvas", entity_to_u64(canvas).into())
            .with_argument("element", entity_to_u64(thumb).into())
            .with_argument("image", EditorHostValue::from_json(bad_image.clone()));
        let bad_response = services.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &bad_request);
        assert_eq!(
            bad_response.error.as_ref().map(|error| &error.kind),
            Some(&EditorHostErrorKind::InvalidArguments),
            "{bad_image} -> {bad_response:?}"
        );
    }

    // Headless editor refuses Window-scope SetElementImage.
    let headless = EditorServices::headless(EditorSession::new()).unwrap();
    let refused = headless.dispatch(&acacia_editor::host::EditorHost::new(), metrics, &set_request);
    assert_eq!(
        refused.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::State),
        "{refused:?}"
    );
}
