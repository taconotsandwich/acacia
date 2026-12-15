use super::*;
use acacia_app::Plugin;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowId, WindowState, Windows};
use {
    acacia_ui::UiPlugin,
    acacia_ui_core::CompiledUiDocumentLoader,
    acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UiCanvas, UiSelectionKey},
};

const MARKUP: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#title, #input { display: block; width: 180px; height: 24px; }
#view { width: 180px; height: 60px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }
</style><template name="row"><label id="label" class="row"
acacia-item-key="$key" acacia-bind-text="$item.label"></label></template></head>
<body><label id="title" acacia-bind-text="caption">authored</label>
<input id="input" type="text" value="initial" />
<acacia-list-view id="view" acacia-items="rows" acacia-item-template="row"></acacia-list-view>
</body></html>"#;

fn canvas(app: &mut App, target_window: WindowId) -> Entity {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let bytes = acacia_ui_compiler::compile_ui_document("conformance.html", MARKUP, &manifest)
        .unwrap()
        .to_bytes();
    let id = acacia_core::AssetId::new();
    let document = CompiledUiDocumentLoader
        .load(&bytes, &mut LoadContext::new(id))
        .unwrap();
    let handle = Handle::new(id);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UiCanvas {
            document: handle,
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
    UiPlugin.build(&mut app);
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
    assert_eq!(app.world.resource::<UiPresentationSnapshot>().documents().len(), 2);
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
        let store = app.world.resource::<UiDocumentStore>();
        for entity in canvases {
            let state = store.get(entity).unwrap();
            let title = state.element_handle("title").unwrap();
            let changed = state.document_instance().get() == instance;
            assert_eq!(
                acacia_ui_mount::presentation_text(state, title).unwrap(),
                if changed { "bound in the plugin" } else { "authored" }
            );
            let records =
                acacia_ui_mount::presentation_collection(state, acacia_ui_api::UiCollectionId::from_name("rows"))
                    .unwrap();
            assert_eq!(records.len(), usize::from(changed));
            if changed {
                let label = state
                    .collection_item_handle(
                        state.element_handle("view").unwrap(),
                        &UiSelectionKey::Integer(2),
                        "label",
                    )
                    .unwrap();
                assert_eq!(
                    acacia_ui_mount::presentation_text(state, label).unwrap(),
                    "written after recycling"
                );
            }
        }
    }
    for entity in canvases {
        app.world.despawn(entity);
    }
    app.update();
    assert!(app.world.resource::<UiPresentationSnapshot>().documents().is_empty());
}

#[derive(Clone, Default)]
#[acacia_script_rs::script]
struct ListenerDriver {
    registered: bool,
}

impl acacia_script_rs::Update for ListenerDriver {
    fn update(&mut self, ctx: &mut acacia_script_rs::ScriptCtx<'_>) {
        if self.registered {
            return;
        }
        let Some(title) = ctx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| Some(snapshot.documents().first()?.elements.first()?.element))
        else {
            return;
        };
        let listeners = [Self::fault, Self::write].map(|method| acacia_script_rs::ui::UiListener::method(ctx, method));
        for listener in listeners {
            listener
                .register(
                    ctx,
                    title,
                    UiEventId::Click,
                    UiEventPhase::End,
                    acacia_ui_api::UiListenerOptions {
                        capture: false.into(),
                        passive: false.into(),
                        once: true.into(),
                    },
                )
                .expect("the player installed the Rust listener host");
        }
        self.registered = true;
    }
}

impl ListenerDriver {
    fn fault(&mut self, _event: &mut acacia_ui_script::UiEvent<'_>, _ctx: &mut acacia_script_rs::ScriptCtx<'_>) {
        panic!("listener fault fixture");
    }

    fn write(&mut self, event: &mut acacia_ui_script::UiEvent<'_>, ctx: &mut acacia_script_rs::ScriptCtx<'_>) {
        assert_eq!(event.target(), event.current_target());
        event.prevent_default();
        ctx.resource_mut::<UiPresentationCommands>()
            .unwrap()
            .set_text(event.target(), "listener wrote");
    }
}

#[test]
fn a_rust_listener_fault_does_not_stop_the_next_bound_method() {
    use acacia_ui_mount::action_events::{UiActionSink, dispatch::dispatch_next};

    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let mut app = super::super::fixture_app();
    UiPlugin.build(&mut app);
    app.add_resource(WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    });
    let canvas = canvas(&mut app, PRIMARY_WINDOW_ID);
    app.run_once();
    let title = app
        .world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle("title")
        .unwrap();
    app.world.resource_mut::<UiPresentationCommands>().declare_access(title);
    ui_script_snapshot_system(&mut app.world);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "acacia_runtime::ListenerDriver");
    run_native_boot_attach(&mut app).unwrap();
    app.update();

    {
        let mut queue = app.world.resources().borrow_mut::<EngineEventQueue>().unwrap();
        let store = app.world.resource::<UiDocumentStore>();
        let mounted = store.get(canvas).unwrap();
        assert!(UiActionSink::new(&mut queue).push_node(
            mounted,
            canvas,
            mounted.resolve(title).unwrap(),
            PRIMARY_WINDOW_ID.0,
            UiEventId::Click.at(UiEventPhase::End),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Pointer(UiPointerFacts {
                pointer: UiPointerId::ZERO,
                pointer_type: UiPointerType::Mouse,
                button: UiPointerButton::Primary,
                buttons: UiPointerButtons::EMPTY,
                window_x: 0.0,
                window_y: 0.0,
                delta_x: 0.0,
                delta_y: 0.0,
                pressure: UiUnitScalar::ZERO,
                click_count: 1,
            })),
        ));
    }
    assert!(dispatch_next(&mut app.world).unwrap().2.default_prevented);
    let store = app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(canvas).unwrap(), title).unwrap(),
        "listener wrote"
    );
}
