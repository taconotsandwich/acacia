#![cfg(not(target_arch = "wasm32"))]

use acacia_core::engine::EntityBits;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2, WindowId};
use acacia_events::EngineEventQueue;
use acacia_input::InputPlugin;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_node::{NodeAsset, NodeAssetLoader};
use acacia_script_cs::test_harness::CoreClrTestHost;
use acacia_scripting_build::script_test_assembly::{ScriptTestAssemblyPaths, build_script_test_assembly};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_ui::UIPlugin;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId, UICollectionId, UIDocumentInstanceId,
    UIEventId, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIValue,
};
use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_node_document};
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UIActionQueueExt, UIActionSource, UICanvas, UIDocumentStore,
    UISelectionKey, presentation_collection, presentation_element_rect, presentation_text,
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowInputFrames, WindowState, Windows};

const SECONDARY: WindowId = acacia_core::engine::window_id_from_raw(27);
const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#title, #note { display: block; width: 180px; height: 24px; }
#note.narrow { width: 137px; }
.mark { color: #00ff00; }
acacia-list-view { width: 180px; height: 60px; overflow-y: scroll; }
.row { display: block; height: 20px; }
button { width: 160px; height: 20px; }
#faded { visibility: hidden; }
#gone { display: none; }
</style><template name="row"><div class="row" acacia-item-key="$key" style="height: 20px">
<button id="edit" acacia-bind-text="$item.label">Edit</button>
</div></template></head><body>
<label id="title" acacia-bind-text="caption">authored title</label>
<label id="note">authored note</label>
<label id="faded"></label><label id="gone"></label>
<acacia-list-view id="view" acacia-items="rows" acacia-item-template="row"></acacia-list-view>
<input id="field" type="text" value="a😀é">
</body></html>"#;

fn staged() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_ui_ffi::register();
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        build_script_test_assembly(&workspace).expect("stage ScriptTestAssembly")
    })
}

fn host() -> (&'static CoreClrTestHost, PathBuf) {
    let paths = staged();
    let host = CoreClrTestHost::shared(&paths.runtime_config).expect("CoreCLR host init should succeed");
    (host, paths.assembly_dll.clone())
}

fn mount(app: &mut App, document: Handle<NodeAsset>, window: WindowId) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(window)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(320.0, 240.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(true)
            .with_face_camera(false),
    );
    entity
}

fn app_with_two_mounts() -> (App, [Entity; 2]) {
    let manifest = assemble_authoring_manifest(&[]).unwrap();
    let bytes = compile_ui_node_document("managed-ui.html", MARKUP, &manifest)
        .unwrap()
        .to_node_bytes()
        .unwrap();
    let id = AssetId::new();
    let document = NodeAssetLoader.load(&bytes, &mut LoadContext::new(id)).unwrap();
    let handle = Handle::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, document));

    let mut app = App::new();
    app.add_plugin(InputPlugin);
    app.add_plugin(UIPlugin);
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
    let canvases = [
        mount(&mut app, handle.clone(), PRIMARY_WINDOW_ID),
        mount(&mut app, handle, SECONDARY),
    ];
    app.run_once();
    (app, canvases)
}

fn assert_native_state(app: &App, canvases: [Entity; 2], stage: u32) {
    let store = app.world.resource::<UIDocumentStore>();
    for (index, canvas) in canvases.into_iter().enumerate() {
        let state = store.get(canvas).unwrap();
        let changed = index == 1;
        let title = state.element_handle(&app.world, "title").unwrap();
        let note = state.element_handle(&app.world, "note").unwrap();
        assert_eq!(
            presentation_text(&app.world, state, title).unwrap(),
            if changed { "managed title" } else { "authored title" }
        );
        assert_eq!(
            presentation_text(&app.world, state, note).unwrap(),
            if changed { "managed café 樹" } else { "authored note" }
        );
        let rect = presentation_element_rect(&app.world, state, note).unwrap();
        assert_eq!(
            rect.window,
            if changed {
                SECONDARY.value()
            } else {
                PRIMARY_WINDOW_ID.value()
            }
        );
        assert_eq!(rect.width.get(), if changed && stage < 2 { 137.0 } else { 180.0 });
        let records = presentation_collection(state, UICollectionId::from_name("rows")).unwrap();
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
            let key = UISelectionKey::Integer(if stage == 0 { 30 } else { 100 });
            let item = state
                .collection_item_handle(
                    &app.world,
                    state.element_handle(&app.world, "view").unwrap(),
                    &key,
                    "edit",
                )
                .unwrap();
            assert_eq!(
                presentation_text(&app.world, state, item).unwrap(),
                if stage == 0 { "row 30" } else { "after recycling" }
            );
            if stage == 0 {
                assert_eq!(state.focused_node, Some(state.resolve(&app.world, item).unwrap()));
            }
        } else {
            assert!(state.focused_node.is_none());
        }
    }
}

#[test]
fn managed_presentation_mutates_compiled_mounts_and_reports_recycled_handles() {
    let (host, assembly_dll) = host();
    let _serial = host.serial();
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature and the shared runtime stays loaded.
    let step: unsafe extern "C" fn(u32, u64, u64) -> i32 = unsafe {
        host.runtime().get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.UIPresentationProbe, ScriptTestAssembly",
            "Step",
        )
    }
    .expect("managed presentation callback resolves in the existing host");
    let (mut app, canvases) = app_with_two_mounts();
    let bits = canvases.map(|entity| ((entity.generation() as u64) << 32) | entity.index() as u64);
    for stage in 0..4 {
        {
            enter_world(&mut app.world, |_| {
                assert_eq!(
                    // SAFETY: `step` is `UIPresentationProbe.Step`, resolved above with its exact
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
    assert!(app.world.resource::<UIDocumentStore>().canvas_entities().is_empty());
}

/// One click on `element` of `canvas`, reported the way the input pass reports
/// one.
fn click(app: &mut App, canvas: Entity, element: Entity) {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::NONE,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 0.0,
        click_count: 1,
    };
    assert!(app.world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        UIActionSource {
            node: element,
            ..Default::default()
        },
        SECONDARY,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts)),
    ));
}

#[derive(Clone)]
enum RecordedOp {
    SetText {
        canvas: Entity,
        element: Entity,
        text: String,
    },
    SetBinding {
        canvas: Entity,
        binding: UIBindingId,
        value: UIValue,
    },
}

struct ForwardSnapshot {
    canvas: Entity,
    instance: UIDocumentInstanceId,
    root: Entity,
    elements: std::collections::HashMap<String, Entity>,
    events: Vec<(u64, u64, Vec<u8>)>,
}

struct FallbackMount {
    canvas: Entity,
    instance: UIDocumentInstanceId,
    root: Entity,
    elements: std::collections::HashMap<String, Entity>,
}

#[derive(Default)]
struct TestFallback {
    snapshot: std::cell::RefCell<Option<FallbackMount>>,
    recorded: std::cell::RefCell<Vec<RecordedOp>>,
}

impl acacia_ui_ffi::UIDomFallback for TestFallback {
    fn is_mounted(&self, canvas: Entity) -> bool {
        self.document_instance(canvas).is_some()
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        self.snapshot
            .borrow()
            .as_ref()
            .filter(|m| m.canvas == canvas)
            .map(|m| m.instance)
    }

    fn root(&self, canvas: Entity) -> Option<Entity> {
        self.snapshot
            .borrow()
            .as_ref()
            .filter(|m| m.canvas == canvas)
            .map(|m| m.root)
    }

    fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        self.snapshot
            .borrow()
            .as_ref()
            .is_some_and(|m| m.canvas == canvas && (m.root == element || m.elements.values().any(|&e| e == element)))
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.snapshot
            .borrow()
            .as_ref()
            .filter(|m| m.canvas == canvas)
            .and_then(|m| m.elements.get(id).copied())
    }

    fn set_text_content(
        &self,
        canvas: Entity,
        element: Entity,
        text: &str,
    ) -> Result<bool, acacia_scripting_core::StatusCode> {
        self.recorded.borrow_mut().push(RecordedOp::SetText {
            canvas,
            element,
            text: text.to_owned(),
        });
        Ok(true)
    }

    fn set_binding(
        &self,
        canvas: Entity,
        binding: UIBindingId,
        value: UIValue,
    ) -> Result<bool, acacia_scripting_core::StatusCode> {
        self.recorded
            .borrow_mut()
            .push(RecordedOp::SetBinding { canvas, binding, value });
        Ok(true)
    }
}

#[test]
fn managed_presentation_on_a_thread_without_the_world_reaches_it_through_a_proxy() {
    let (host, assembly_dll) = host();
    let _serial = host.serial();
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature and the shared runtime stays loaded.
    let step: unsafe extern "C" fn(u32, u64, u64) -> i32 = unsafe {
        host.runtime().get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.UIPresentationProxyProbe, ScriptTestAssembly",
            "Step",
        )
    }
    .expect("managed proxy callback resolves in the existing host");
    let (mut app, canvases) = app_with_two_mounts();
    let bits = canvases.map(|entity| ((entity.generation() as u64) << 32) | entity.index() as u64);

    // The presenting thread holds no world, only a bound `UIDomFallback` for
    // the one canvas this thread presents to it.
    let (deliver, deliveries) = std::sync::mpsc::channel::<(u32, ForwardSnapshot)>();
    let (answer, answers) = std::sync::mpsc::channel::<(i32, Vec<RecordedOp>, Vec<acacia_ui_api::UIEvent>)>();
    let target_canvas = canvases[1];
    let presenter = std::thread::spawn(move || {
        let fallback = std::rc::Rc::new(TestFallback::default());
        let _bound = acacia_ui_ffi::bind_dom_fallback(fallback.clone());
        for (stage, forward) in deliveries {
            *fallback.snapshot.borrow_mut() = Some(FallbackMount {
                canvas: forward.canvas,
                instance: forward.instance,
                root: forward.root,
                elements: forward.elements,
            });
            let status = if stage == 0 {
                // SAFETY: `step` is `UIPresentationProxyProbe.Step`, resolved above with its exact
                // native signature from the static shared runtime, which accepts calls from any native
                // thread. This thread binds no world, so the probe reaches DOM operations only through
                // the bound `UIDomFallback`.
                unsafe { step(stage, bits[0], bits[1]) }
            } else {
                0
            };
            let ops = std::mem::take(&mut *fallback.recorded.borrow_mut());
            let events = forward
                .events
                .into_iter()
                .map(|(frame, sequence, wire)| {
                    acacia_ui_api::event_codec::decode_ui_event(&wire, Some(target_canvas), Some(frame), Some(sequence))
                        .unwrap()
                })
                .collect();
            answer.send((status, ops, events)).unwrap();
        }
    });

    let mut cursor = 0u64;
    let mut run = |app: &mut App, stage: u32| {
        let (instance, root, elements) = {
            let store = app.world.resource::<UIDocumentStore>();
            let state = store.get(canvases[1]).unwrap();
            (
                state.document_instance(),
                state.root(),
                state.authored_handles(&app.world),
            )
        };
        let (next, wire) = app
            .world
            .resource::<EngineEventQueue>()
            .ui_event_wire_since(cursor, Some(canvases[1]));
        cursor = next;
        let events = wire.into_iter().map(|r| (r.frame, r.sequence, r.wire)).collect();
        deliver
            .send((
                stage,
                ForwardSnapshot {
                    canvas: canvases[1],
                    instance,
                    root,
                    elements,
                    events,
                },
            ))
            .unwrap();
        let (status, recorded, events) = answers.recv().unwrap();
        assert_eq!(status, 0, "managed proxy stage {stage}");
        (recorded, events)
    };

    let (recorded, _) = run(&mut app, 0);
    assert_eq!(recorded.len(), 2, "each write is recorded once");
    for op in recorded {
        match op {
            RecordedOp::SetText { canvas, element, text } => {
                UIDocumentStore::with_instance_mut(&mut app.world, canvas, |w, s| {
                    acacia_ui_mount::dom::ops::set_text_content(w, s, element, &text).unwrap()
                });
            }
            RecordedOp::SetBinding { canvas, binding, value } => {
                let converted = acacia_ui_mount::dom::ops::to_binding_value(&value).unwrap();
                UIDocumentStore::with_instance_mut(&mut app.world, canvas, |w, s| {
                    acacia_ui_mount::set_presentation_binding(w, s, binding, converted).unwrap()
                });
            }
        }
    }
    app.update();
    let note = {
        let store = app.world.resource::<UIDocumentStore>();
        let text = |canvas: Entity, id: &str| {
            let state = store.get(canvas).unwrap();
            presentation_text(&app.world, state, state.element_handle(&app.world, id).unwrap())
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
            .element_handle(&app.world, "note")
            .unwrap()
    };

    click(&mut app, canvases[1], note);
    let (recorded, events) = run(&mut app, 1);
    assert!(recorded.is_empty(), "taking forwarded events records nothing");
    let clicks: Vec<_> = events
        .iter()
        .filter(|event| event.event_type() == "click" && event.target() == note)
        .collect();
    assert_eq!(clicks.len(), 1, "expected one forwarded click on the note");
    assert!(clicks[0].as_pointer().is_some());
    drop(deliver);
    presenter.join().unwrap();
}
