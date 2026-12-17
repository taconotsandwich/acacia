//! End-to-end self-destroy lifecycle test for a linked native Rust script.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_app::{ControlledClock, MinimalPlugins};
use acacia_node::{
    NODE_FILE_FORMAT, NodeComponentRegistry, NodePlugin, load_node_file_into_world, parse_node_file, save_node,
};
use acacia_script_host::{diagnostics::ScriptFault, diagnostics::install_fault_observer};
use acacia_script_rs::script::{Awake, OnDestroy, ScriptCtx, Update, script};
use uuid::Uuid;

const FIXED_STEP_SECS: f32 = 1.0 / 60.0;
const PROBE_SCRIPT_NAME: &str = "acacia_runtime::LifecycleProbe";

static LIFECYCLE_LOCK: Mutex<()> = Mutex::new(());
static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Linked native probe that follows `Awake -> Update(1) -> Update(2) + destroy -> OnDestroy`.
#[script]
#[derive(Clone, Default)]
struct LifecycleProbe {
    update_calls: u32,
}

impl Awake for LifecycleProbe {
    fn awake(&mut self, _cx: &mut ScriptCtx<'_>) {
        record_event("Attach");
    }
}

impl Update for LifecycleProbe {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        self.update_calls += 1;
        match self.update_calls {
            1 => record_event("Update(1)"),
            2 => {
                cx.destroy(cx.entity());
                record_event("Update(2)");
            }
            extra => record_event(&format!("Update({extra})")),
        }
    }
}

impl OnDestroy for LifecycleProbe {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx<'_>) {
        record_event("Destroy");
    }
}

fn record_event(label: &str) {
    TRACE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(label.to_owned());
}

fn snapshot_trace() -> Vec<String> {
    TRACE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

fn clear_trace() {
    TRACE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
}

#[test]
fn native_script_self_destroy_lifecycle_fires_exact_sequence_and_tears_down() {
    let _guard = LIFECYCLE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_trace();

    let mut app = super::fixture_app();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    crate::rust_scripts::wire_native_rust_scripts(&mut app).expect("native scripts must wire");
    crate::install_pending_script_attach_pass(&mut app);

    let clock = ControlledClock {
        frame_delta_secs: FIXED_STEP_SECS,
        fixed_delta_secs: Some(FIXED_STEP_SECS),
    };
    clock.install(&mut app).expect("controlled 60Hz clock must install");

    let fault_count = Arc::new(AtomicUsize::new(0));
    let observed_faults = Arc::clone(&fault_count);
    let _fault_guard = install_fault_observer(
        &mut app.world,
        Arc::new(move |_fault: ScriptFault<'_>| {
            observed_faults.fetch_add(1, Ordering::SeqCst);
        }),
    );

    let file_id = Uuid::new_v4();
    let root_id = Uuid::new_v4();
    let child_id = Uuid::new_v4();
    let source = format!(
        "[node_file]\n\
         id = \"{file_id}\"\n\
         name = \"NativeLifecycleProbe\"\n\
         format_version = {NODE_FILE_FORMAT}\n\
         \n\
         [[node]]\n\
         id = \"{root_id}\"\n\
         name = \"Root\"\n\
         dimension = \"general\"\n\
         \n\
         [[node]]\n\
         id = \"{child_id}\"\n\
         name = \"ScriptedChild\"\n\
         parent = \"{root_id}\"\n\
         dimension = \"general\"\n\
         \n\
         [node.scripts.\"{PROBE_SCRIPT_NAME}\"]\n"
    );
    let file = parse_node_file(&source).expect("lifecycle probe node file must parse");
    load_node_file_into_world(&mut app.world, &file).expect("lifecycle probe scene must load");

    let root_entity = app.world.lookup_by_id(root_id).expect("root node must spawn");
    let child_entity = app
        .world
        .lookup_by_id(child_id)
        .expect("scripted child node must spawn");

    crate::rust_scripts::run_native_boot_attach(&mut app).expect("lifecycle probe must attach at boot");
    assert_eq!(
        snapshot_trace(),
        vec!["Attach"],
        "boot attach must invoke Awake once before the first frame"
    );
    assert_eq!(fault_count.load(Ordering::SeqCst), 0);

    let probe_column = crate::rust_scripts::native_script_registry(&app)
        .expect("wiring linked-in scripts must store the registry handle")
        .iter()
        .find(|entry| entry.name().as_str() == PROBE_SCRIPT_NAME)
        .expect("LifecycleProbe must be registered")
        .component_type_id()
        .expect("LifecycleProbe must have an ECS column");

    // Frame 1: first Update runs without tearing down the scripted entity.
    clock.advance(&mut app);
    app.run_once();
    assert_eq!(snapshot_trace(), vec!["Attach", "Update(1)"]);
    assert!(app.world.is_alive(child_entity));
    assert_eq!(app.world.lookup_by_id(child_id), Some(child_entity));
    assert!(app.world.has_component_by_id(child_entity, probe_column));
    assert_eq!(fault_count.load(Ordering::SeqCst), 0);

    // Frame 2: second Update calls `cx.destroy(cx.entity())` and flushes teardown in-frame.
    clock.advance(&mut app);
    app.update();
    assert_eq!(
        snapshot_trace(),
        vec!["Attach", "Update(1)", "Update(2)", "Destroy"],
        "two-frame self-destroy must fire Attach, Update(1), Update(2), Destroy in order"
    );
    assert_eq!(fault_count.load(Ordering::SeqCst), 0, "native script must not fault");
    assert!(!app.world.is_alive(child_entity));
    assert_eq!(app.world.lookup_by_id(child_id), None);
    assert!(!app.world.has_component_by_id(child_entity, probe_column));
    assert!(app.world.is_alive(root_entity));
    assert_eq!(app.world.lookup_by_id(root_id), Some(root_entity));

    let live_scripted_entities = app
        .world
        .entities()
        .filter(|&entity| app.world.has_component_by_id(entity, probe_column))
        .count();
    assert_eq!(live_scripted_entities, 0, "no scripted entities may survive teardown");

    let live_children = app
        .world
        .get_component::<acacia_ecs::hierarchy::Children>(root_entity)
        .map_or(0, |children| children.0.len());
    assert_eq!(live_children, 0, "root must hold zero remaining child entities");

    let saved = {
        let registry = app.world.resource::<NodeComponentRegistry>();
        save_node(
            &app.world,
            &registry,
            file_id,
            "NativeLifecycleProbe",
            &[root_entity, child_entity],
        )
        .expect("root snapshot after child self-destroy must save")
    };
    assert_eq!(saved.nodes.len(), 1);
    assert_eq!(saved.nodes[0].id, root_id);
    assert_eq!(saved.nodes[0].name.as_ref(), "Root");

    // Shutting down the app afterwards must not re-fire OnDestroy or report a fault.
    app.shutdown().expect("app shutdown after self-destroy must succeed");
    assert_eq!(snapshot_trace(), vec!["Attach", "Update(1)", "Update(2)", "Destroy"]);
    assert_eq!(fault_count.load(Ordering::SeqCst), 0);
}
