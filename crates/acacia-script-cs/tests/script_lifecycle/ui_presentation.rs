use super::*;
use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowCommands, WindowId, WindowInputFrames, WindowState, Windows,
};
use {
    acacia_ui::UiPlugin,
    acacia_ui_api::UiCollectionId,
    acacia_ui_core::{CompiledUiDocument, CompiledUiDocumentLoader},
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentStore,
        UiSelectionKey, presentation_collection, presentation_element_rect, presentation_text,
    },
};

const SECONDARY: WindowId = WindowId(27);
const MARKUP: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#title, #note { display: block; width: 180px; height: 24px; }
list-view { width: 180px; height: 60px; overflow-y: scroll; }
.row { display: block; height: 20px; }
button { width: 160px; height: 20px; }
</style><ui-template name="row"><div class="row" data-item-key="$key">
<button id="edit" data-bind-text="$item.label">Edit</button>
</div></ui-template></head><body>
<label id="title" data-bind-text="caption">authored title</label>
<label id="note">authored note</label>
<list-view id="view" data-items="rows" data-item-template="row" item-height="20"></list-view>
</body></html>"#;

pub(super) fn retain_exports() {
    use acacia_ui_ffi as ui;
    std::hint::black_box(
        ui::acacia_ui_presentation_execute
            as unsafe extern "C" fn(
                *const u8,
                i32,
                acacia_scripting_core::abi::Out<'_, *mut u8>,
                acacia_scripting_core::abi::Out<'_, i32>,
            ) -> acacia_script_cs::StatusCode,
    );
    std::hint::black_box(
        ui::acacia_ui_presentation_result_release as unsafe extern "C" fn(*mut u8, i32),
    );
    std::hint::black_box(
        ui::acacia_ui_presentation_actions_read
            as unsafe extern "C" fn(acacia_script_cs::types::FfiEntity, u64, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        ui::acacia_ui_presentation_canvas_alive
            as extern "C" fn(
                acacia_script_cs::types::FfiEntity,
            ) -> acacia_script_cs::types::FfiBool,
    );
}

fn mount(app: &mut App, document: Handle<CompiledUiDocument>, window: WindowId) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: window,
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
        },
    );
    entity
}

fn app_with_two_mounts() -> (App, [Entity; 2]) {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let bytes = acacia_ui_compiler::compile_ui_document("managed-ui.html", MARKUP, &manifest)
        .unwrap()
        .to_bytes();
    let id = AssetId::new();
    let document = CompiledUiDocumentLoader
        .load(&bytes, &mut LoadContext::new(id))
        .unwrap();
    let handle = Handle::new(id);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));

    let mut app = App::new();
    app.add_plugin(UiPlugin);
    let primary = WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(primary.clone());
    windows.insert(WindowState {
        id: SECONDARY,
        width: 640,
        height: 480,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    app.add_resource(primary);
    app.add_resource(windows);
    app.add_resource(WindowCommands::default());
    app.add_resource(WindowInputFrames::default());
    app.add_resource(acacia_input::InputResource::new());
    let canvases = [
        mount(&mut app, handle.clone(), PRIMARY_WINDOW_ID),
        mount(&mut app, handle, SECONDARY),
    ];
    app.run_once();
    (app, canvases)
}

fn assert_native_state(app: &App, canvases: [Entity; 2], stage: u32) {
    let store = app.world.resource::<UiDocumentStore>();
    for (index, canvas) in canvases.into_iter().enumerate() {
        let state = store.get(canvas).unwrap();
        let changed = index == 1;
        let title = state.element_handle("title").unwrap();
        let note = state.element_handle("note").unwrap();
        assert_eq!(
            presentation_text(state, title).unwrap(),
            if changed {
                "managed title"
            } else {
                "authored title"
            }
        );
        assert_eq!(
            presentation_text(state, note).unwrap(),
            if changed {
                "managed café 樹"
            } else {
                "authored note"
            }
        );
        let rect = presentation_element_rect(&app.world, state, note).unwrap();
        assert_eq!(
            rect.window,
            if changed {
                SECONDARY.0
            } else {
                PRIMARY_WINDOW_ID.0
            }
        );
        assert_eq!(
            rect.width.get(),
            if changed && stage < 2 { 137.0 } else { 180.0 }
        );
        let records = presentation_collection(state, UiCollectionId::from_name("rows")).unwrap();
        assert_eq!(
            records.len(),
            if !changed {
                0
            } else if stage == 0 {
                40
            } else {
                1
            }
        );
        if changed {
            let key = UiSelectionKey::Integer(if stage == 0 { 30 } else { 100 });
            let item = state
                .collection_item_handle(state.element_handle("view").unwrap(), &key, "edit")
                .unwrap();
            assert_eq!(
                presentation_text(state, item).unwrap(),
                if stage == 0 {
                    "row 30"
                } else {
                    "after recycling"
                }
            );
            if stage == 0 {
                assert_eq!(state.focused_node, Some(state.resolve(item).unwrap()));
            }
        } else {
            assert!(state.focused_node.is_none());
        }
    }
}

#[test]
fn managed_presentation_mutates_compiled_mounts_and_reports_recycled_handles() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature and the shared runtime stays loaded.
    let step: unsafe extern "C" fn(u32, u64, u64) -> i32 = unsafe {
        shared_host().runtime().get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.UiPresentationProbe, ScriptTestAssembly",
            "Step",
        )
    }
    .expect("managed presentation callback resolves in the existing host");
    let (mut app, canvases) = app_with_two_mounts();
    let bits = canvases.map(|entity| ((entity.generation() as u64) << 32) | entity.index() as u64);
    for stage in 0..4 {
        {
            acacia_script_cs::ffi::world_ptr::enter_world(&mut app.world, |_| {
                assert_eq!(
                    // SAFETY: `step` is `UiPresentationProbe.Step`, resolved above with its exact
                    // native signature from the static shared runtime. All three arguments are
                    // plain values (the stage and the two canvas entity bit patterns), and
                    // `enter_world` binds `app.world` for the managed presentation edits.
                    unsafe { step(stage, bits[0], bits[1]) },
                    0,
                    "managed stage {stage}"
                );
            })
            .expect("no world is bound");
        }
        app.update();
        assert_native_state(&app, canvases, stage);
    }
    for canvas in canvases {
        assert!(app.world.despawn(canvas));
    }
    app.update();
    assert!(
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()
            .is_empty()
    );
}

/// One click on `element` of `canvas`, reported the way the input pass reports
/// one.
fn click(app: &mut App, canvas: Entity, element: acacia_ui_api::UiElementId) {
    let facts = acacia_ui_api::UiPointerFacts {
        pointer: acacia_ui_api::UiPointerId::new(1),
        pointer_type: acacia_ui_api::UiPointerType::Mouse,
        button: acacia_ui_api::UiPointerButton::Primary,
        buttons: acacia_ui_api::UiPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: acacia_ui_api::UiUnitScalar::ZERO,
        click_count: 1,
    };
    assert!(
        app.world
            .resource_mut::<acacia_ui_mount::UiActionStream>()
            .push(
                canvas,
                acacia_ui_mount::UiActionSource {
                    node: 0,
                    element,
                    ..Default::default()
                },
                SECONDARY.0,
                acacia_ui_api::UiEventId::Click.at(acacia_ui_api::UiEventPhase::End),
                acacia_ui_api::UiActionModifiers::EMPTY,
                acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Pointer(
                    facts
                )),
            )
    );
}

#[test]
fn managed_presentation_on_a_thread_without_the_world_reaches_it_through_a_proxy() {
    use acacia_ui::script::{
        UiPresentationForward, UiPresentationForwarder, UiPresentationProxy,
        apply_presentation_messages,
    };
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature and the shared runtime stays loaded.
    let step: unsafe extern "C" fn(u32, u64, u64) -> i32 = unsafe {
        shared_host().runtime().get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.UiPresentationProxyProbe, ScriptTestAssembly",
            "Step",
        )
    }
    .expect("managed proxy callback resolves in the existing host");
    let (mut app, canvases) = app_with_two_mounts();
    let bits = canvases.map(|entity| ((entity.generation() as u64) << 32) | entity.index() as u64);

    // The presenting thread holds no world, only a proxy for the one canvas
    // this thread presents to it.
    let (deliver, deliveries) = std::sync::mpsc::channel::<(u32, UiPresentationForward)>();
    let (answer, answers) = std::sync::mpsc::channel::<(i32, Vec<Vec<u8>>)>();
    let presenter = std::thread::spawn(move || {
        let proxy = UiPresentationProxy::default();
        let _bound = proxy.bind();
        for (stage, forward) in deliveries {
            proxy.receive(forward);
            // SAFETY: `step` is `UiPresentationProxyProbe.Step`, resolved above with its exact
            // native signature from the static shared runtime, which accepts calls from any native
            // thread. It takes only plain values (stage and canvas bits); this thread binds no
            // world, so the probe reaches presentation state only through the bound `proxy`.
            let status = unsafe { step(stage, bits[0], bits[1]) };
            answer.send((status, proxy.take_recorded())).unwrap();
        }
    });
    let mut forwarder = UiPresentationForwarder::default();
    forwarder.present(canvases[1]);
    let mut run = |app: &mut App, stage: u32| {
        let forward = forwarder.forward(&app.world).expect("something to deliver");
        deliver.send((stage, forward)).unwrap();
        let (status, recorded) = answers.recv().unwrap();
        assert_eq!(status, 0, "managed proxy stage {stage}");
        recorded
    };

    let recorded = run(&mut app, 0);
    assert_eq!(recorded.len(), 2, "each write batch is recorded once");
    apply_presentation_messages(&app.world, &recorded);
    app.update();
    let note = {
        let store = app.world.resource::<UiDocumentStore>();
        let text = |canvas: Entity, id: &str| {
            let state = store.get(canvas).unwrap();
            presentation_text(state, state.element_handle(id).unwrap())
                .unwrap()
                .to_owned()
        };
        assert_eq!(text(canvases[1], "note"), "proxied note");
        assert_eq!(text(canvases[1], "title"), "proxied title");
        assert_eq!(text(canvases[0], "note"), "authored note");
        assert_eq!(text(canvases[0], "title"), "authored title");
        store
            .get(canvases[1])
            .unwrap()
            .element_handle("note")
            .unwrap()
    };

    click(&mut app, canvases[1], note);
    assert!(
        run(&mut app, 1).is_empty(),
        "reading actions records nothing"
    );
    drop(deliver);
    presenter.join().unwrap();
}
