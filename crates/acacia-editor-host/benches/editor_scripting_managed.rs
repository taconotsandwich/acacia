//! Instruction counts for CoreCLR-backed editor scripting hot paths: managed
//! entry-point invocations (idle tick, event dispatch, menu validators),
//! window snapshot refreshes and presents across 1 vs 8 open extension windows,
//! end-to-end CoreCLR gizmo drawing, and idle host ticks with a visible
//! extension window whose `OnUpdate` interval has not elapsed.

use std::any::Any;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorPanelSnapshot, EditorState, Node};
use acacia_editor_host::editor_events::EditorEvent;
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::services_for_session;
use acacia_editor_host::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, EditorGizmoDrawing, ExtensionProvider, LoadedEditorDeclarations,
    ManagedEditorDeclarations, disabled_commands, open_windows, raise_editor_event,
};
use acacia_editor_host::presentation::{
    EditorDomForward, EditorDomForwarder, EditorDomOp, EditorDomProxy, PresentationEndpoint, PresentationPayload,
    PresentationUIEvent,
};
use acacia_editor_host::render_coordinator::gizmos::ExtensionGizmos;
use acacia_editor_host::scripting_bench::{
    has_pending_work, present_extension_windows, refresh_managed_windows, set_presentation_endpoint, tick_editor_code,
    update_extension_windows,
};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{UICommandError, UIDocumentInstanceId};
use acacia_ui_mount::{MountedUIInstance, UIDocumentStore};
use criterion::{Bencher, Criterion, measurement::Measurement};
use uuid::Uuid;

#[path = "support/counted.rs"]
mod counted;
#[path = "support/managed_fixture.rs"]
mod managed_fixture;

use counted::{count, heap_filler};

const WINDOW_PANEL_ID: &str = "bench.panel";
const OPEN_PANEL_COMMAND: &str = "menu:Bench/Open Panel";
const DISABLED_ACTION_COMMAND: &str = "menu:Bench/Action";

const PANEL_MARKUP: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<label id="title" acacia-bind-text="caption">Bench Panel</label>"#,
    r#"<button id="go">Run</button>"#,
    r#"</body></html>"#,
);

struct BenchPresentationEndpoint(EditorDomProxy);

impl PresentationEndpoint for BenchPresentationEndpoint {
    fn bind(&self) -> Box<dyn Any> {
        Box::new(())
    }

    fn receive(&self, payload: PresentationPayload) {
        self.0.receive(
            *payload
                .downcast::<EditorDomForward>()
                .expect("benchmark presentation delivery"),
        );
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

struct ManagedBenchSession {
    services: Rc<EditorServices>,
    declarations: ManagedEditorDeclarations,
    _world: Option<World>,
    proxy: Option<EditorDomProxy>,
}

impl ManagedBenchSession {
    fn start(plugin: &Path, with_presentation: bool) -> Self {
        let mut session = EditorSession::new();
        session.new_world(None);
        let services = services_for_session(session);
        let proxy = if with_presentation {
            let proxy = EditorDomProxy::default();
            set_presentation_endpoint(&services, Some(Rc::new(BenchPresentationEndpoint(proxy.clone()))));
            Some(proxy)
        } else {
            None
        };
        let declarations = {
            let _scope = services.extension_scope();
            CoreClrDeclarationProducer
                .startup_declarations(Some(plugin), None, &[], &|_| Ok(()))
                .expect("load managed benchmark plugin")
        };
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                declarations.clone(),
                ExtensionProvider::CoreClr,
            ))
            .expect("install managed benchmark extensions");
        Self {
            services,
            declarations,
            _world: None,
            proxy,
        }
    }

    fn open_panels(&mut self, count: usize) -> Vec<String> {
        for _ in 0..count {
            self.services
                .execute_extension_command(OPEN_PANEL_COMMAND)
                .expect("open benchmark window instance");
        }
        self.services.sync_extension_windows();
        let open = open_windows().expect("read open benchmark windows");
        assert_eq!(open.len(), count, "expected {count} open benchmark windows");
        open.into_keys().collect()
    }

    fn mount_canvases(&mut self, ids: &[String]) -> BTreeMap<String, Entity> {
        let proxy = self.proxy.as_ref().expect("presentation proxy installed").clone();
        let mut world = World::new();
        world.insert_resource(UIDocumentStore::new());
        world.insert_resource(EngineEventQueue::new());
        let document = Arc::new(acacia_editor_test_support::ui_documents::document(PANEL_MARKUP));
        let mut forwarder = EditorDomForwarder::default();
        let mut canvases = BTreeMap::new();
        for id in ids {
            let canvas = world.spawn();
            let instance = MountedUIInstance::mount(&mut world, canvas, Arc::clone(&document), None);
            world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
            forwarder.present(canvas);
            canvases.insert(id.clone(), canvas);
        }
        proxy.receive(forwarder.forward(&world).expect("present mounted canvases"));
        self._world = Some(world);
        canvases
    }
}

impl Drop for ManagedBenchSession {
    fn drop(&mut self) {
        self.services.shutdown_with_host();
    }
}

/// Count `work` while `services.extension_scope()` is active outside the
/// Callgrind start/stop markers, matching session-thread dispatch.
fn count_in_scope<S, R>(
    b: &mut Bencher<'_, Instructions>,
    mut setup: impl FnMut() -> S,
    services_of: impl Fn(&S) -> &Rc<EditorServices>,
    mut work: impl FnMut(&mut S) -> R,
    mut check: impl FnMut(&S, &R),
) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut state = setup();
            let filler = heap_filler();
            let result = {
                let services = Rc::clone(services_of(&state));
                let _scope = services.extension_scope();
                Instructions.start();
                let result = black_box(work(&mut state));
                let _ = Instructions.end(());
                result
            };
            drop(filler);
            check(&state, &result);
        }
        Instructions.zero()
    });
}

struct WindowSnapshotState {
    session: ManagedBenchSession,
    ids: Vec<String>,
}

struct WindowPresentState {
    session: ManagedBenchSession,
    canvases: BTreeMap<String, Entity>,
}

struct GizmoFrameState {
    _session: ManagedBenchSession,
    snapshot: EditorPanelSnapshot,
    gizmos: ExtensionGizmos,
}

struct IdleVisibleWindowState {
    session: ManagedBenchSession,
    tick_at: Instant,
}

fn setup_gizmo_frame(plugin: &Path, node_count: usize) -> GizmoFrameState {
    let session = ManagedBenchSession::start(plugin, false);
    let drawer = session
        .declarations
        .gizmos
        .iter()
        .find(|drawer| drawer.method == "DrawBenchGizmo")
        .expect("benchmark plugin declares DrawBenchGizmo")
        .clone();

    let mut nodes = Vec::with_capacity(node_count);
    for index in 0..node_count {
        let mut node = Node::new(
            Uuid::from_u128(0x2000 + index as u128).to_string(),
            format!("GizmoNode {index}"),
        );
        node.position = [index as f32, 0.5, 0.0];
        node.order = index as i32;
        let mut fields = Table::new();
        fields.insert("range".to_owned(), Value::Float(2.5));
        node.scripts.insert(drawer.component.clone(), Value::Table(fields));
        nodes.push(node);
    }
    let mut state = EditorState::default();
    state.new_world("assets/worlds/managed_gizmos.acacia");
    state.set_nodes(nodes);
    state.select_node(&Uuid::from_u128(0x2000).to_string());
    let snapshot = state.snapshot();

    let mut gizmos = ExtensionGizmos::new(
        &[drawer],
        &[ExtensionProvider::CoreClr],
        Box::new(EditorGizmoDrawing::new(Vec::new())),
    )
    .expect("extension gizmos initialized");
    // Warm up the CoreCLR gizmo entry point and JIT before measuring a frame.
    let warmup = gizmos.draw(&snapshot);
    assert!(warmup.errors.is_empty(), "gizmo warmup failed: {:?}", warmup.errors);
    assert_eq!(warmup.shapes.len(), node_count);
    GizmoFrameState {
        _session: session,
        snapshot,
        gizmos,
    }
}

fn setup_idle_visible_window(plugin: &Path) -> IdleVisibleWindowState {
    let session = ManagedBenchSession::start(plugin, false);
    {
        let mut dock = session.services.dock().borrow_mut();
        assert!(dock.open_or_select_panel(WINDOW_PANEL_ID));
        dock.resolve();
    }
    session.services.sync_extension_windows();
    assert!(
        session.services.dock().borrow().is_panel_visible(WINDOW_PANEL_ID),
        "benchmark panel must be visible in the dock"
    );
    assert!(
        has_pending_work(&session.services),
        "visible extension window must keep has_pending_work true"
    );

    let t0 = Instant::now();
    {
        let _scope = session.services.extension_scope();
        session.services.deliver_editor_events();
        let updated = update_extension_windows(&session.services, t0);
        let (code_changed, tick) = tick_editor_code(&session.services);
        session.services.deliver_editor_events();
        assert!(
            !updated,
            "initial visible tick arms UpdateInterval without running OnUpdate"
        );
        assert!(!code_changed && !tick.ran && !tick.updates_subscribed && !tick.work_due);
    }
    assert!(has_pending_work(&session.services));

    IdleVisibleWindowState {
        session,
        tick_at: t0 + Duration::from_millis(16),
    }
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let fixture =
        PathBuf::from(std::env::var_os("ACACIA_BENCH_FIXTURE").expect("the managed editor fixture must be prepared"));
    let dotnet = managed_fixture::dotnet_dir(&fixture);
    let plugin = managed_fixture::plugin_assembly(&fixture);
    acacia_editor::project::EnvOverrides {
        editor_dotnet_dir: Some(dotnet.clone()),
    }
    .install();
    assert_eq!(
        acacia_editor::project::resolve_editor_dotnet_dir().as_deref(),
        Some(dotnet.as_path()),
        "managed benchmark must resolve the prepared deterministic editor build"
    );
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});

    let mut group = c.benchmark_group("editor_scripting_managed");

    criterion_case!(group, "editor.scripting.managed.tick-idle", |b| {
        count(
            b,
            || {
                let session = ManagedBenchSession::start(&plugin, false);
                let (changed, tick) = tick_editor_code(&session.services);
                assert!(!changed && !tick.ran && !tick.updates_subscribed && !tick.work_due);
                session
            },
            |session| tick_editor_code(&session.services),
            |_, &(changed, tick)| {
                assert!(!changed && !tick.ran && !tick.updates_subscribed && !tick.work_due);
            },
        );
    });

    criterion_case!(group, "editor.scripting.managed.raise-event", |b| {
        let event_json = EditorEvent::PlayModeChanged("Edit").to_json();
        count_in_scope(
            b,
            || {
                let session = ManagedBenchSession::start(&plugin, false);
                {
                    let _scope = session.services.extension_scope();
                    raise_editor_event(&event_json).expect("warmup raise_editor_event");
                }
                session
            },
            |session| &session.services,
            |_| raise_editor_event(&event_json),
            |_, result| assert!(result.is_ok(), "{result:?}"),
        );
    });

    criterion_case!(group, "editor.scripting.managed.disabled-commands", |b| {
        count_in_scope(
            b,
            || {
                let session = ManagedBenchSession::start(&plugin, false);
                {
                    let _scope = session.services.extension_scope();
                    let warmup = disabled_commands().expect("warmup disabled_commands");
                    assert_eq!(warmup, [DISABLED_ACTION_COMMAND]);
                }
                session
            },
            |session| &session.services,
            |_| disabled_commands(),
            |_, result| {
                assert_eq!(
                    result.as_ref().expect("disabled commands"),
                    &[DISABLED_ACTION_COMMAND.to_owned()]
                );
            },
        );
    });

    criterion_parameterized_cases!(
        group,
        [
            ("editor.scripting.managed.window-snapshot.1-window", 1_usize),
            ("editor.scripting.managed.window-snapshot.8-windows", 8_usize),
        ],
        |b, &window_count| {
            count(
                b,
                || {
                    let mut session = ManagedBenchSession::start(&plugin, false);
                    let ids = session.open_panels(window_count);
                    refresh_managed_windows(&session.services).expect("warmup refresh_managed_windows");
                    WindowSnapshotState { session, ids }
                },
                |state| refresh_managed_windows(&state.session.services),
                |state, result| {
                    assert!(result.is_ok(), "{result:?}");
                    assert!(
                        state
                            .ids
                            .iter()
                            .all(|id| state.session.services.extension_window_content(id).is_some())
                    );
                },
            );
        }
    );

    criterion_parameterized_cases!(
        group,
        [
            ("editor.scripting.managed.present-windows.1-window", 1_usize),
            ("editor.scripting.managed.present-windows.8-windows", 8_usize),
        ],
        |b, &window_count| {
            count(
                b,
                || {
                    let mut session = ManagedBenchSession::start(&plugin, true);
                    let ids = session.open_panels(window_count);
                    let canvases = session.mount_canvases(&ids);
                    present_extension_windows(&session.services, &canvases).expect("warmup present_extension_windows");
                    WindowPresentState { session, canvases }
                },
                |state| present_extension_windows(&state.session.services, &state.canvases),
                |state, result| {
                    assert!(result.is_ok(), "{result:?}");
                    let proxy = state.session.proxy.as_ref().expect("proxy");
                    assert!(state.canvases.iter().all(|(id, &canvas)| {
                        state.session.services.extension_window_content(id).is_some() && proxy.is_mounted(canvas)
                    }));
                },
            );
        }
    );

    criterion_case!(group, "editor.scripting.managed.gizmo-frame.100-nodes", |b| {
        count(
            b,
            || setup_gizmo_frame(&plugin, 100),
            |state| state.gizmos.draw(&state.snapshot),
            |_, frame| {
                assert!(frame.errors.is_empty(), "{:?}", frame.errors);
                assert_eq!(frame.shapes.len(), 100);
            },
        );
    });

    criterion_case!(group, "editor.scripting.managed.tick-visible-window.idle", |b| {
        count_in_scope(
            b,
            || setup_idle_visible_window(&plugin),
            |state| &state.session.services,
            |state| {
                let updated = update_extension_windows(&state.session.services, state.tick_at);
                let (code_changed, tick) = tick_editor_code(&state.session.services);
                state.session.services.deliver_editor_events();
                (updated, code_changed, tick)
            },
            |state, &(updated, code_changed, tick)| {
                assert!(!updated, "idle visible window must not fire OnUpdate before interval");
                assert!(!code_changed && !tick.ran && !tick.updates_subscribed && !tick.work_due);
                assert!(
                    has_pending_work(&state.session.services),
                    "visible extension window keeps has_pending_work true"
                );
            },
        );
    });

    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, root, destination] = args.as_slice()
        && action == "prepare"
    {
        managed_fixture::prepare(Path::new(root), Path::new(destination));
        return;
    }
    benches();
}
