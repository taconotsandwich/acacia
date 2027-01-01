//! Host-side instruction counts for editor scripting hot paths: event
//! observation and hierarchy diffing, DOM proxy write validation and per-canvas
//! event draining, and gizmo batch construction over flat and deep hierarchies.

use std::cell::{Cell, RefCell};
use std::hint::black_box;
use std::rc::Rc;
use std::sync::Arc;

use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorPanelSnapshot, EditorState, Node};
use acacia_editor_host::builds::BuildStage;
use acacia_editor_host::editor_events::{EditorCode, EditorCodeError, EditorEvent, EditorEvents, PlayModeHook};
use acacia_editor_host::import_watcher::ImportedAssetChanges;
use acacia_editor_host::managed_editor::ExtensionProvider;
use acacia_editor_host::presentation::{EditorDomForwarder, EditorDomOp, EditorDomProxy};
use acacia_editor_host::render_coordinator::gizmos::{ExtensionGizmos, GizmoDrawError, GizmoDrawing};
use acacia_editor_protocol::events::EditorEventKind;
use acacia_editor_protocol::viewport::{GizmoBatch, GizmoBatchResult};
use acacia_events::{EngineEventQueue, entity_to_u64};
use acacia_script_manifest::editor::GizmoDrawerDeclaration;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId, UIEventId, UIEventPhase, UIPointerButton,
    UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIValue,
};
use acacia_ui_mount::{MountedUIInstance, UIActionQueueExt, UIActionSource, UIDocumentStore};
use criterion::{Criterion, criterion_main};
use uuid::Uuid;

#[path = "support/counted.rs"]
mod counted;

use counted::count;

const GIZMO_COMPONENT: &str = "Bench.GizmoMarker";

const DOM_MARKUP: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<label id="title" acacia-bind-text="caption">initial</label>"#,
    r#"<label id="note">authored</label>"#,
    r#"<input id="gain" type="range" min="0" max="1" step="0.01" value="0.2" />"#,
    r#"<input id="mute" type="checkbox" />"#,
    r#"<button id="go">Go</button>"#,
    r#"</body></html>"#,
);

fn node_id(index: usize) -> String {
    Uuid::from_u128(0x1000 + index as u128).to_string()
}

struct BenchEditorCode {
    subscribed: u32,
    raised: Cell<usize>,
    menu_reads: Cell<usize>,
    last_hierarchy: Cell<(usize, usize, usize)>,
}

impl BenchEditorCode {
    fn new(subscribed: u32) -> Rc<Self> {
        Rc::new(Self {
            subscribed,
            raised: Cell::new(0),
            menu_reads: Cell::new(0),
            last_hierarchy: Cell::new((0, 0, 0)),
        })
    }

    fn reset_counts(&self) {
        self.raised.set(0);
        self.menu_reads.set(0);
        self.last_hierarchy.set((0, 0, 0));
    }
}

impl EditorCode for BenchEditorCode {
    fn run_hooks(&self, _hook: PlayModeHook) -> Result<(), EditorCodeError> {
        Ok(())
    }

    fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        (self.subscribed & kind.bit()) != 0
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), EditorCodeError> {
        self.raised.set(self.raised.get() + 1);
        if let EditorEvent::HierarchyChanged {
            added,
            removed,
            modified,
        } = event
        {
            self.last_hierarchy.set((added.len(), removed.len(), modified.len()));
        }
        black_box(event);
        Ok(())
    }

    fn disabled_commands(&self) -> Result<Vec<String>, EditorCodeError> {
        self.menu_reads.set(self.menu_reads.get() + 1);
        Ok(Vec::new())
    }

    fn run_build_processors(&self, _stage: &BuildStage) -> Result<Vec<String>, EditorCodeError> {
        Ok(Vec::new())
    }

    fn run_asset_postprocessors(&self, _changes: &ImportedAssetChanges) -> Result<Vec<String>, EditorCodeError> {
        Ok(Vec::new())
    }
}

struct EventDeliveryState {
    session: Rc<RefCell<EditorSession>>,
    events: EditorEvents,
    code: Rc<BenchEditorCode>,
}

fn setup_event_delivery(node_count: usize, subscribed: u32) -> EventDeliveryState {
    let root_id = node_id(0);
    let mut nodes = Vec::with_capacity(node_count);
    nodes.push(Node::new(&root_id, "Root"));
    for index in 1..node_count {
        let mut node = Node::new(node_id(index), format!("Node {index}"));
        node.parent_id = Some(root_id.clone());
        node.order = index as i32;
        nodes.push(node);
    }
    let mut state = EditorState::default();
    state.new_world("assets/worlds/bench.acacia");
    state.set_nodes(nodes);
    let session = Rc::new(RefCell::new(EditorSession::from_state(state)));
    let events = EditorEvents::default();
    let code = BenchEditorCode::new(subscribed);
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    code.reset_counts();

    let target = node_id(node_count / 2);
    let renamed = session.borrow_mut().rename_node(&target, "Node Updated");
    assert!(renamed.is_success(), "rename node failed: {}", renamed.message);
    EventDeliveryState { session, events, code }
}

struct DomRecordState {
    proxy: EditorDomProxy,
    ops: Vec<EditorDomOp>,
}

fn setup_dom_record(op_count: usize) -> DomRecordState {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    let canvas = world.spawn();
    let document = Arc::new(acacia_editor_test_support::ui_documents::document(DOM_MARKUP));
    let instance = MountedUIInstance::mount(&mut world, canvas, document, None);
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);

    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).expect("presented canvas snapshot"));

    let canvas_bits = entity_to_u64(canvas);
    let title = entity_to_u64(proxy.get_element_by_id(canvas, "title").expect("title"));
    let note = entity_to_u64(proxy.get_element_by_id(canvas, "note").expect("note"));
    let gain = entity_to_u64(proxy.get_element_by_id(canvas, "gain").expect("gain"));
    let mute = entity_to_u64(proxy.get_element_by_id(canvas, "mute").expect("mute"));

    let mut ops = Vec::with_capacity(op_count);
    for index in 0..op_count {
        let op = match index % 8 {
            0 => EditorDomOp::SetTextContent {
                canvas: canvas_bits,
                element: note,
                text: format!("note-{index}"),
            },
            1 => EditorDomOp::SetClass {
                canvas: canvas_bits,
                element: title,
                token: "accent".to_owned(),
                enabled: index % 16 < 8,
            },
            2 => EditorDomOp::SetState {
                canvas: canvas_bits,
                element: title,
                name: "armed".to_owned(),
                enabled: index % 16 < 8,
            },
            3 => EditorDomOp::SetNumber {
                canvas: canvas_bits,
                element: gain,
                value: 0.25 + (index as f64) * 0.005,
            },
            4 => EditorDomOp::SetChecked {
                canvas: canvas_bits,
                element: mute,
                value: index % 16 < 8,
            },
            5 => EditorDomOp::SetEnabled {
                canvas: canvas_bits,
                element: mute,
                value: index % 16 >= 8,
            },
            6 => EditorDomOp::SetHidden {
                canvas: canvas_bits,
                element: gain,
                value: index % 16 < 8,
            },
            _ => EditorDomOp::SetBinding {
                canvas: canvas_bits,
                binding: UIBindingId::from_name("caption"),
                value: UIValue::Text(format!("caption-{index}")),
            },
        };
        ops.push(op);
    }
    DomRecordState { proxy, ops }
}

struct DomDrainState {
    proxy: EditorDomProxy,
    canvases: Vec<Entity>,
}

fn push_click(world: &mut World, canvas: Entity, button: Entity, frame: u64) {
    let pointer = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 12.0,
        window_y: 24.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 1.0,
        click_count: 1,
    };
    assert!(world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        UIActionSource {
            node: button,
            authored_id: "go".into(),
            ..Default::default()
        },
        acacia_core::engine::window_id_from_raw(frame),
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer)),
    ));
}

fn setup_dom_drain(canvas_count: usize, event_count: usize) -> DomDrainState {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    let document = Arc::new(acacia_editor_test_support::ui_documents::document(DOM_MARKUP));

    let mut forwarder = EditorDomForwarder::default();
    let mut canvases = Vec::with_capacity(canvas_count);
    for _ in 0..canvas_count {
        let canvas = world.spawn();
        let instance = MountedUIInstance::mount(&mut world, canvas, Arc::clone(&document), None);
        world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
        forwarder.present(canvas);
        canvases.push(canvas);
    }

    let proxy = EditorDomProxy::default();
    proxy.receive(forwarder.forward(&world).expect("initial presented canvases"));
    let buttons: Vec<Entity> = canvases
        .iter()
        .map(|&canvas| proxy.get_element_by_id(canvas, "go").expect("go button"))
        .collect();

    for index in 0..event_count {
        let slot = index % canvas_count;
        push_click(&mut world, canvases[slot], buttons[slot], 1);
    }
    let delivery = forwarder.forward(&world).expect("forwarded UI events");
    assert_eq!(delivery.events().len(), event_count);
    proxy.receive(delivery);
    DomDrainState { proxy, canvases }
}

struct StubGizmoDrawing {
    targets: Rc<Cell<usize>>,
    runs: Rc<Cell<usize>>,
}

impl GizmoDrawing for StubGizmoDrawing {
    fn draw(&mut self, _provider: ExtensionProvider, batch: &GizmoBatch) -> Result<GizmoBatchResult, GizmoDrawError> {
        self.targets.set(batch.targets.len());
        self.runs.set(batch.runs.len());
        black_box(batch);
        Ok(GizmoBatchResult::default())
    }
}

struct GizmoBatchState {
    snapshot: EditorPanelSnapshot,
    gizmos: ExtensionGizmos,
    targets: Rc<Cell<usize>>,
    runs: Rc<Cell<usize>>,
}

fn gizmo_script_value(range: f64) -> Value {
    let mut table = Table::new();
    table.insert("range".to_owned(), Value::Float(range));
    Value::Table(table)
}

fn setup_gizmo_batch(node_count: usize, deep_chain: bool) -> GizmoBatchState {
    let mut nodes = Vec::with_capacity(node_count);
    for index in 0..node_count {
        let mut node = Node::new(node_id(index), format!("Gizmo {index}"));
        if deep_chain && index > 0 {
            node.parent_id = Some(node_id(index - 1));
            node.position = [1.0, 0.25, -0.5];
        } else {
            node.position = [index as f32, 0.0, 0.0];
        }
        node.order = index as i32;
        node.scripts.insert(GIZMO_COMPONENT.to_owned(), gizmo_script_value(2.5));
        nodes.push(node);
    }
    let mut state = EditorState::default();
    state.new_world("assets/worlds/gizmos.acacia");
    state.set_nodes(nodes);
    state.select_node(&node_id(node_count - 1));
    let snapshot = state.snapshot();

    let drawer = GizmoDrawerDeclaration {
        component: GIZMO_COMPONENT.to_owned(),
        type_name: "Bench.Gizmos".to_owned(),
        method: "DrawMarker".to_owned(),
        selected: true,
        not_selected: true,
    };
    let targets = Rc::new(Cell::new(0));
    let runs = Rc::new(Cell::new(0));
    let gizmos = ExtensionGizmos::new(
        &[drawer],
        &[ExtensionProvider::CoreClr],
        Box::new(StubGizmoDrawing {
            targets: Rc::clone(&targets),
            runs: Rc::clone(&runs),
        }),
    )
    .expect("gizmos installed");
    GizmoBatchState {
        snapshot,
        gizmos,
        targets,
        runs,
    }
}

fn suite(c: &mut Criterion<Instructions>) {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let mut group = c.benchmark_group("editor_scripting_host");

    criterion_case!(
        group,
        "editor.scripting.events.deliver-no-subscribers.1000-nodes",
        |b| {
            count(
                b,
                || setup_event_delivery(1_000, 0),
                |state| state.events.deliver(&state.session),
                |state, &refreshed| {
                    assert!(refreshed, "authoring rename still invalidates menu state");
                    assert_eq!(state.code.raised.get(), 0, "no subscribers receive events");
                    assert_eq!(state.code.menu_reads.get(), 1);
                },
            );
        }
    );

    criterion_case!(
        group,
        "editor.scripting.events.deliver-hierarchy-subscribed.1000-nodes",
        |b| {
            count(
                b,
                || setup_event_delivery(1_000, EditorEventKind::HierarchyChanged.bit()),
                |state| state.events.deliver(&state.session),
                |state, &refreshed| {
                    assert!(refreshed);
                    assert_eq!(state.code.raised.get(), 1);
                    assert_eq!(state.code.last_hierarchy.get(), (0, 0, 1));
                    assert_eq!(state.code.menu_reads.get(), 1);
                },
            );
        }
    );

    criterion_case!(group, "editor.scripting.dom-proxy.record-ops.64", |b| {
        count(
            b,
            || setup_dom_record(64),
            |state| {
                for op in state.ops.drain(..) {
                    state.proxy.record(op).expect("valid DOM op");
                }
            },
            |state, ()| {
                assert_eq!(state.proxy.take_recorded().len(), 64);
            },
        );
    });

    criterion_case!(
        group,
        "editor.scripting.dom-proxy.drain-events.16-canvases.256-events",
        |b| {
            count(
                b,
                || setup_dom_drain(16, 256),
                |state| {
                    let mut total = 0_usize;
                    for &canvas in &state.canvases {
                        let drained = state.proxy.take_event_wire(canvas);
                        total += drained.len();
                        black_box(drained);
                    }
                    total
                },
                |state, &total| {
                    assert_eq!(total, 256);
                    assert!(
                        state
                            .canvases
                            .iter()
                            .all(|&canvas| state.proxy.take_event_wire(canvas).is_empty())
                    );
                },
            );
        }
    );

    criterion_case!(group, "editor.scripting.gizmos.batch-flat.500-nodes", |b| {
        count(
            b,
            || setup_gizmo_batch(500, false),
            |state| state.gizmos.draw(&state.snapshot),
            |state, frame| {
                assert!(frame.errors.is_empty(), "{:?}", frame.errors);
                assert_eq!(state.targets.get(), 500);
                assert_eq!(state.runs.get(), 1);
            },
        );
    });

    criterion_case!(group, "editor.scripting.gizmos.batch-deep-hierarchy.256-nodes", |b| {
        count(
            b,
            || setup_gizmo_batch(256, true),
            |state| state.gizmos.draw(&state.snapshot),
            |state, frame| {
                assert!(frame.errors.is_empty(), "{:?}", frame.errors);
                assert_eq!(state.targets.get(), 256);
                assert_eq!(state.runs.get(), 1);
            },
        );
    });

    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);
criterion_main!(benches);
