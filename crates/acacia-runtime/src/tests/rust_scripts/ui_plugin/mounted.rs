use super::*;
use acacia_app::Plugin;
use acacia_events::u64_to_entity;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIEventId, UIEventPhase, UIPointerButton,
    UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowId, WindowState, Windows};
use {
    acacia_node::NodeAssetLoader,
    acacia_ui::UIPlugin,
    acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UISelectionKey},
};

const STYLES: &str = "\
html, body { margin: 0; padding: 0; }
#title, #input { display: block; width: 180px; height: 24px; }
#view { width: 180px; height: 60px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }";

fn build_conformance_ui_document() -> acacia_node::NodeAsset {
    use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId, UIPropertyId};
    use acacia_ui_core::node_document::{
        UIBindingKind, UIBindingSlotDef, UIBindingTarget, UICollectionFieldDef, UICollectionViewDef, UIElementBinding,
        UIElementNode, UIItemBindingDef, UIItemSource, UIItemTemplateDef, UINode, UINodeDocument, UINodeKind,
        UISourceLocation, UIStyleEntry,
    };
    use uuid::Uuid;

    let src = UISourceLocation {
        document: "conformance.html".into(),
        line: 1,
    };
    let html_id = Uuid::from_u128(1);
    let body_id = Uuid::from_u128(2);
    let title_id = Uuid::from_u128(3);
    let title_text_id = Uuid::from_u128(4);
    let input_id = Uuid::from_u128(5);
    let view_id = Uuid::from_u128(6);
    let tpl_label_id = Uuid::from_u128(7);
    let label_field = UICollectionFieldId::from_name("label");
    let digest = acacia_ui_api::merge_authoring_fragments(&[acacia_ui_core::core_authoring_fragment()])
        .unwrap()
        .digest();
    let elem =
        |tag: &str, dom_id: Option<&str>, classes: Vec<&str>, attributes: Vec<(&str, &str)>, children: Vec<Uuid>| {
            UINodeKind::Element(UIElementNode {
                tag: tag.into(),
                dom_id: dom_id.map(str::to_owned),
                classes: classes.into_iter().map(str::to_owned).collect(),
                local_id: None,
                attributes: attributes
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
                inline_style_css: None,
                is_select_picker: false,
                children,
            })
        };
    UINodeDocument {
        root: html_id,
        nodes: vec![
            UINode {
                id: html_id,
                parent: None,
                instance: None,
                source: src.clone(),
                kind: elem("html", None, vec![], vec![], vec![body_id]),
            },
            UINode {
                id: body_id,
                parent: Some(html_id),
                instance: None,
                source: src.clone(),
                kind: elem("body", None, vec![], vec![], vec![title_id, input_id, view_id]),
            },
            UINode {
                id: title_id,
                parent: Some(body_id),
                instance: None,
                source: src.clone(),
                kind: elem("label", Some("title"), vec![], vec![], vec![title_text_id]),
            },
            UINode {
                id: title_text_id,
                parent: Some(title_id),
                instance: None,
                source: src.clone(),
                kind: UINodeKind::Text("authored".into()),
            },
            UINode {
                id: input_id,
                parent: Some(body_id),
                instance: None,
                source: src.clone(),
                kind: elem(
                    "input",
                    Some("input"),
                    vec![],
                    vec![("type", "text"), ("value", "initial")],
                    vec![],
                ),
            },
            UINode {
                id: view_id,
                parent: Some(body_id),
                instance: None,
                source: src.clone(),
                kind: elem("acacia-list-view", Some("view"), vec![], vec![], vec![]),
            },
            UINode {
                id: tpl_label_id,
                parent: None,
                instance: None,
                source: src,
                kind: elem("label", Some("label"), vec!["row"], vec![], vec![]),
            },
        ],
        instances: Vec::new(),
        styles: vec![UIStyleEntry::Inline(STYLES.into())],
        binding_slots: vec![UIBindingSlotDef {
            id: UIBindingId::from_name("caption"),
            name: "caption".into(),
            kind: UIBindingKind::Text,
        }],
        bindings: vec![UIElementBinding {
            element: title_id,
            target: UIBindingTarget::Property(UIPropertyId::TEXT),
            slot: 0,
            inverted: false,
        }],
        item_templates: vec![UIItemTemplateDef {
            name: "row".into(),
            root: tpl_label_id,
        }],
        item_bindings: vec![UIItemBindingDef {
            template: 0,
            element: tpl_label_id,
            target: UIBindingTarget::Property(UIPropertyId::TEXT),
            source: UIItemSource::Field(label_field),
            inverted: false,
        }],
        collection_views: vec![UICollectionViewDef {
            element: view_id,
            collection: UICollectionId::from_name("rows"),
            name: "rows".into(),
            template: 0,
            overscan: None,
        }],
        tables: Vec::new(),
        collection_fields: vec![UICollectionFieldDef {
            id: label_field,
            name: "label".into(),
            kind: UIBindingKind::Text,
        }],
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: digest,
        source_document: "conformance.html".into(),
    }
    .to_node_asset()
    .unwrap()
}

fn canvas(app: &mut App, target_window: WindowId) -> Entity {
    let compiled = build_conformance_ui_document();
    let bytes = acacia_node::binary::write::write_binary(&compiled.0).unwrap();
    let id = acacia_core::AssetId::new();
    let document = NodeAssetLoader.load(&bytes, &mut LoadContext::new(id)).unwrap();
    let handle = Handle::new(id);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document_id: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [320.0, 240.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: None,
        },
    );
    entity
}

#[test]
fn a_linked_script_mutates_compiled_mounts_and_rejects_recycled_handles() {
    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let mut app = super::super::fixture_app();
    script_fixture::script_ui_plugin_reset();
    app.add_plugin(acacia_input::InputPlugin);
    UIPlugin.build(&mut app);
    let primary = WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(primary.clone());
    let secondary = WindowId(27);
    windows.insert(WindowState {
        id: secondary,
        width: 640,
        height: 480,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    app.add_resource(primary);
    app.add_resource(windows);
    app.add_resource(WindowCommands::default());
    let canvases = [canvas(&mut app, PRIMARY_WINDOW_ID), canvas(&mut app, secondary)];
    app.run_once();
    assert_eq!(app.world.resource::<UIPresentationSnapshot>().documents().len(), 2);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "acacia_runtime::MountedDriver");
    run_native_boot_attach(&mut app).unwrap();
    for _ in 0..7 {
        app.update();
    }
    assert_eq!(script_fixture::script_ui_plugin_mounted_stage(), 6);
    let instance = script_fixture::script_ui_plugin_mounted_instance();
    {
        let store = app.world.resource::<UIDocumentStore>();
        for entity in canvases {
            let state = store.get(entity).unwrap();
            let title = state.element_handle(&app.world, "title").unwrap();
            let changed = state.document_instance().value() == instance;
            assert_eq!(
                acacia_ui_mount::presentation_text(&app.world, state, title).unwrap(),
                if changed { "bound in the plugin" } else { "authored" }
            );
            let records =
                acacia_ui_mount::presentation_collection(state, acacia_ui_api::UICollectionId::from_name("rows"))
                    .unwrap();
            assert_eq!(records.len(), usize::from(changed));
            if changed {
                let label = state
                    .collection_item_handle(
                        &app.world,
                        state.element_handle(&app.world, "view").unwrap(),
                        &UISelectionKey::Integer(2),
                        "label",
                    )
                    .unwrap();
                assert_eq!(
                    acacia_ui_mount::presentation_text(&app.world, state, label).unwrap(),
                    "written after recycling"
                );
            }
        }
    }
    for entity in canvases {
        app.world.despawn(entity);
    }
    app.update();
    assert!(app.world.resource::<UIPresentationSnapshot>().documents().is_empty());
}

#[derive(Clone, Default)]
#[acacia_script_rs::script::script]
struct ListenerDriver {
    registered: bool,
}

impl acacia_script_rs::script::Update for ListenerDriver {
    fn update(&mut self, ctx: &mut acacia_script_rs::script::ScriptCtx<'_>) {
        if self.registered {
            return;
        }
        let Some((canvas, title)) = ctx.resource::<UIPresentationSnapshot>().and_then(|snapshot| {
            let document = snapshot.documents().first()?;
            Some((document.canvas, u64_to_entity(document.elements.first()?.element)))
        }) else {
            return;
        };
        let listeners =
            [Self::fault, Self::write].map(|method| acacia_script_rs::script::UIListener::method(ctx, method));
        let mut presentation = ctx.ui_presentation(canvas);
        for listener in listeners {
            presentation
                .add_event_listener(
                    title,
                    "click",
                    acacia_ui_api::UIListenerOptions {
                        capture: false.into(),
                        passive: false.into(),
                        once: true.into(),
                    },
                    listener,
                )
                .expect("the player installed the Rust listener host");
        }
        self.registered = true;
    }
}

impl ListenerDriver {
    fn fault(&mut self, _event: &mut acacia_ui_script::UIEvent, _ctx: &mut acacia_script_rs::script::ScriptCtx<'_>) {
        panic!("listener fault fixture");
    }

    fn write(&mut self, event: &mut acacia_ui_script::UIEvent, ctx: &mut acacia_script_rs::script::ScriptCtx<'_>) {
        assert_eq!(event.target(), event.current_target());
        event.prevent_default();
        ctx.resource_mut::<UIPresentationCommands>()
            .unwrap()
            .set_text(event.target(), "listener wrote");
    }
}

/// An app with `canvas` mounted and `ListenerDriver` attached to a fresh
/// entity, updated until the driver has put its two `once` listeners on
/// `#title`: the app, the canvas, `#title` and the driver's entity.
fn listener_driver_app() -> (App, Entity, Entity, Entity) {
    let mut app = super::super::fixture_app();
    UIPlugin.build(&mut app);
    app.add_resource(WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    });
    let canvas = canvas(&mut app, PRIMARY_WINDOW_ID);
    app.run_once();
    let title = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&app.world, "title")
        .unwrap();
    app.world.resource_mut::<UIPresentationCommands>().declare_access(title);
    ui_script_snapshot_system(&mut app.world);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let driver = author_on_new(&mut app, "acacia_runtime::ListenerDriver");
    run_native_boot_attach(&mut app).unwrap();
    app.update();
    (app, canvas, title, driver)
}

/// Whether code listens for a click on `title`.
fn title_heard(app: &App, canvas: Entity, title: Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let mounted = store.get(canvas).unwrap();
    acacia_ui_mount::action_events::has_listener(
        &app.world,
        mounted,
        mounted.resolve(&app.world, title).unwrap(),
        UIEventId::Click.at(UIEventPhase::End),
    )
}

#[test]
fn a_rust_listener_fault_does_not_stop_the_next_bound_method() {
    use acacia_ui_mount::action_events::{UIActionSink, dispatch::dispatch_next};

    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let (mut app, canvas, title, _) = listener_driver_app();

    {
        let mut queue = app.world.resources().borrow_mut::<EngineEventQueue>().unwrap();
        let store = app.world.resource::<UIDocumentStore>();
        let mounted = store.get(canvas).unwrap();
        assert!(UIActionSink::new(&mut queue).push_node(
            &app.world,
            mounted,
            canvas,
            mounted.resolve(&app.world, title).unwrap(),
            PRIMARY_WINDOW_ID.0,
            UIEventId::Click.at(UIEventPhase::End),
            UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Pointer(UIPointerFacts {
                pointer: UIPointerId::NONE,
                pointer_type: UIPointerType::Mouse,
                button: UIPointerButton::Primary,
                buttons: UIPointerButtons::EMPTY,
                window_x: 0.0,
                window_y: 0.0,
                delta_x: 0.0,
                delta_y: 0.0,
                pressure: UIUnitScalar::ZERO,
                click_count: 1,
            })),
        ));
    }
    assert!(dispatch_next(&mut app.world).unwrap().2.default_prevented);
    let store = app.world.resource::<UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(&app.world, store.get(canvas).unwrap(), title).unwrap(),
        "listener wrote"
    );
}

#[test]
fn a_despawned_rust_script_leaves_no_listener_on_the_document() {
    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let (mut app, canvas, title, driver) = listener_driver_app();
    assert!(title_heard(&app, canvas, title));

    assert!(app.world.despawn(driver));

    assert!(!title_heard(&app, canvas, title));
}

#[derive(Clone, Default)]
#[acacia_script_rs::script::script]
struct PresentationDriver {
    stage: u32,
    first_id: Option<acacia_ui_api::UIListenerId>,
}

impl acacia_script_rs::script::Update for PresentationDriver {
    fn update(&mut self, ctx: &mut acacia_script_rs::script::ScriptCtx<'_>) {
        let docs: Vec<_> = ctx
            .resource::<UIPresentationSnapshot>()
            .map(|snapshot| {
                snapshot
                    .documents()
                    .iter()
                    .filter_map(|doc| Some((doc.canvas, u64_to_entity(doc.elements.first()?.element))))
                    .collect()
            })
            .unwrap_or_default();
        if docs.len() < 2 {
            return;
        }
        let [(canvas_a, title_a), (canvas_b, title_b)] = [docs[0], docs[1]];
        let opts = acacia_ui_api::UIListenerOptions {
            capture: false.into(),
            passive: false.into(),
            once: false.into(),
        };
        match self.stage {
            0 => {
                // Element belonging to another canvas must be rejected.
                let wrong_canvas = acacia_script_rs::script::UIListener::method(ctx, Self::on_click);
                assert!(
                    ctx.ui_presentation(canvas_a)
                        .add_event_listener(title_b, "click", opts, wrong_canvas)
                        .is_none()
                );
                // Unknown DOM event name must be rejected without leaking.
                let bad_event = acacia_script_rs::script::UIListener::method(ctx, Self::on_click);
                assert!(
                    ctx.ui_presentation(canvas_a)
                        .add_event_listener(title_a, "not-a-dom-event", opts, bad_event)
                        .is_none()
                );
                let listener_a = acacia_script_rs::script::UIListener::method(ctx, Self::on_click);
                let id_a = ctx
                    .ui_presentation(canvas_a)
                    .add_event_listener(title_a, "click", opts, listener_a)
                    .expect("owning canvas registers listener");
                let listener_b = acacia_script_rs::script::UIListener::method(ctx, Self::on_click);
                let id_b = ctx
                    .ui_presentation(canvas_b)
                    .add_event_listener(title_b, "click", opts, listener_b)
                    .expect("second canvas registers listener");
                assert_ne!(id_a, id_b);
                // Wrong canvas and wrong element must not remove id_a.
                assert!(!ctx.ui_presentation(canvas_b).remove_event_listener(title_a, id_a));
                assert!(!ctx.ui_presentation(canvas_a).remove_event_listener(title_b, id_a));
                self.first_id = Some(id_a);
                self.stage = 1;
            }
            1 => {
                let id_a = self.first_id.expect("registered in stage 0");
                assert!(ctx.ui_presentation(canvas_a).remove_event_listener(title_a, id_a));
                assert!(!ctx.ui_presentation(canvas_a).remove_event_listener(title_a, id_a));
                // Registering again answers a fresh id, never the removed one.
                let replacement = acacia_script_rs::script::UIListener::method(ctx, Self::on_click);
                let id_fresh = ctx
                    .ui_presentation(canvas_a)
                    .add_event_listener(title_a, "click", opts, replacement)
                    .expect("replacement listener registers");
                assert_ne!(id_fresh, id_a);
                assert!(!ctx.ui_presentation(canvas_a).remove_event_listener(title_a, id_a));
                assert!(ctx.ui_presentation(canvas_a).remove_event_listener(title_a, id_fresh));
                self.stage = 2;
            }
            _ => {}
        }
    }
}

impl PresentationDriver {
    fn on_click(&mut self, event: &mut acacia_ui_script::UIEvent, ctx: &mut acacia_script_rs::script::ScriptCtx<'_>) {
        event.prevent_default();
        ctx.resource_mut::<UIPresentationCommands>()
            .unwrap()
            .set_text(event.target(), "presentation clicked");
    }
}

fn push_click(app: &mut App, canvas_entity: Entity, element: Entity) {
    let mut queue = app.world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let store = app.world.resource::<UIDocumentStore>();
    let mounted = store.get(canvas_entity).unwrap();
    assert!(acacia_ui_mount::action_events::UIActionSink::new(&mut queue).push_node(
        &app.world,
        mounted,
        canvas_entity,
        mounted.resolve(&app.world, element).unwrap(),
        PRIMARY_WINDOW_ID.0,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(UIPointerFacts {
            pointer: UIPointerId::NONE,
            pointer_type: UIPointerType::Mouse,
            button: UIPointerButton::Primary,
            buttons: UIPointerButtons::EMPTY,
            window_x: 0.0,
            window_y: 0.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UIUnitScalar::ZERO,
            click_count: 1,
        })),
    ));
}

#[test]
fn a_rust_presentation_scopes_listeners_to_its_canvas_and_supports_removal() {
    use acacia_ui_mount::action_events::dispatch::dispatch_next;

    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let mut app = super::super::fixture_app();
    UIPlugin.build(&mut app);
    app.add_resource(WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    });
    let canvas_a = canvas(&mut app, PRIMARY_WINDOW_ID);
    let canvas_b = canvas(&mut app, PRIMARY_WINDOW_ID);
    app.run_once();
    let (title_a, title_b) = {
        let store = app.world.resource::<UIDocumentStore>();
        (
            store
                .get(canvas_a)
                .unwrap()
                .element_handle(&app.world, "title")
                .unwrap(),
            store
                .get(canvas_b)
                .unwrap()
                .element_handle(&app.world, "title")
                .unwrap(),
        )
    };
    {
        let commands = app.world.resource_mut::<UIPresentationCommands>();
        commands.declare_access(title_a);
        commands.declare_access(title_b);
    }
    ui_script_snapshot_system(&mut app.world);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "acacia_runtime::PresentationDriver");
    run_native_boot_attach(&mut app).unwrap();

    // Stage 0: registers id_a on canvas_a and id_b on canvas_b, rejects cross-canvas calls.
    app.update();
    push_click(&mut app, canvas_a, title_a);
    assert!(dispatch_next(&mut app.world).unwrap().2.default_prevented);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas_a).unwrap(),
            title_a,
        )
        .unwrap(),
        "presentation clicked"
    );

    // Stage 1: removes id_a (and checks slot reuse at next generation); id_b stays live.
    app.update();
    push_click(&mut app, canvas_a, title_a);
    assert!(dispatch_next(&mut app.world).is_none());
    push_click(&mut app, canvas_b, title_b);
    assert!(dispatch_next(&mut app.world).unwrap().2.default_prevented);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas_b).unwrap(),
            title_b,
        )
        .unwrap(),
        "presentation clicked"
    );

    // Despawning canvas_b releases its remaining listener handle-table slot on unmount.
    let live_b = {
        let store = app.world.resource::<UIDocumentStore>();
        store.get(canvas_b).is_some()
    };
    assert!(live_b);
    assert!(app.world.despawn(canvas_b));
    app.update();
    assert!(app.world.resource::<UIDocumentStore>().get(canvas_b).is_none());
}
