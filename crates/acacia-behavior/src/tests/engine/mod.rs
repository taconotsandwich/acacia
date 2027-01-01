//! The native task host through `engine` and `BehaviorInstance`: binding a
//! graph's typed task nodes, the drive loop, and how activations end.

mod binding;
mod drive;
mod exits;
mod world;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{World, WorldAccess};

use super::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType, TaskWorld};
use crate::engine::{BehaviorTaskConfigReader, BehaviorTaskField};
use crate::{
    AbortPolicy, BehaviorGraph, BehaviorInstance, BehaviorOutcome, BehaviorOwner, BehaviorVm, BtNodeKind, ExecutionId,
    ExitCause, LayerStatus, LeafKind, LeafResult, ParallelPolicy, VmError, VmYield,
};

const PROBE: &str = "acacia.test.probe";

/// What the probes and the host did, in order, on the owner entity.
#[derive(Clone, Debug, Default, PartialEq, acacia_ecs::Component)]
struct Log(Vec<String>);

struct ProbeConfig {
    label: String,
    ticks: i32,
}

/// A native task that logs each hook and succeeds on its `Ticks`th tick, or
/// never for zero.
struct Probe {
    label: String,
    ticks: i32,
    ticked: i32,
}

impl NativeTask for Probe {
    fn enter(&mut self, context: &mut NativeTaskContext<'_, '_>) {
        log(context, format!("enter {}", self.label));
    }

    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        self.ticked += 1;
        log(
            context,
            format!("tick {} {} {}", self.label, self.ticked, context.delta_time()),
        );
        if self.ticked == self.ticks {
            LayerStatus::Success
        } else {
            LayerStatus::Running
        }
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, cause: ExitCause) {
        log(context, format!("exit {} {cause:?}", self.label));
    }

    fn feedback(&mut self, context: &mut NativeTaskContext<'_, '_>, outcome: BehaviorOutcome) {
        let line = format!("feedback {} {} {}", self.label, outcome.kind, outcome.value);
        log(context, line);
    }
}

fn log(context: &NativeTaskContext<'_, '_>, line: String) {
    context
        .world()
        .write::<Log>(context.owner(), move |log| log.0.push(line));
}

fn probe_fields() -> Vec<BehaviorTaskField> {
    vec![
        BehaviorTaskField::asset_ref::<BehaviorGraph>("Graph", false),
        BehaviorTaskField::string("Label", false, Some("probe")),
        BehaviorTaskField::choice("Mode", false, &["Calm", "Busy"], Some("Calm")),
        BehaviorTaskField::int("Ticks", false, 0),
    ]
}

fn decode_probe(reader: &BehaviorTaskConfigReader<'_>) -> ProbeConfig {
    ProbeConfig {
        label: reader.string("Label").unwrap_or_default(),
        ticks: reader.int("Ticks"),
    }
}

fn create_probe(config: &ProbeConfig) -> Probe {
    Probe {
        label: config.label.clone(),
        ticks: config.ticks,
        ticked: 0,
    }
}

fn probe_type() -> NativeTaskType {
    NativeTaskType::of_configured(PROBE, &probe_fields(), decode_probe, create_probe).expect("the probe type declares")
}

fn probe_set() -> NativeTaskSet {
    let mut set = NativeTaskSet::default();
    set.register(probe_type()).expect("the probe type registers");
    set
}

/// A configuration value, by the kind the wire format gives it.
enum Value {
    Int(i32),
    Text(&'static str),
    Choice(&'static str),
    Asset(AssetId),
}

/// The configuration bytes of `fields`, which the caller lists in byte order.
fn config(fields: &[(&str, Value)]) -> Vec<u8> {
    let mut bytes = (fields.len() as u32).to_le_bytes().to_vec();
    for (name, value) in fields {
        write_string(&mut bytes, name);
        match value {
            Value::Int(value) => {
                bytes.push(2);
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            Value::Text(text) => {
                bytes.push(4);
                write_string(&mut bytes, text);
            }
            Value::Choice(member) => {
                bytes.push(5);
                write_string(&mut bytes, member);
            }
            Value::Asset(asset) => {
                bytes.push(6);
                bytes.extend_from_slice(asset.value().as_bytes());
            }
        }
    }
    bytes
}

/// A probe node's configuration: its label and after how many ticks it succeeds.
fn probe(label: &'static str, ticks: i32) -> Vec<u8> {
    config(&[("Label", Value::Text(label)), ("Ticks", Value::Int(ticks))])
}

/// A graph whose root region is the behavior tree `write_root` writes.
fn tree(write_root: impl FnOnce(&mut Vec<u8>)) -> BehaviorGraph {
    let mut bytes = header(1);
    write_string(&mut bytes, "Root");
    bytes.push(1);
    write_root(&mut bytes);
    BehaviorGraph::from_runtime_bytes(&bytes).expect("the test graph reads")
}

/// A root FSM whose initial state `Work` runs the tree `write_tree` writes,
/// and an idle state `Rest`.
fn work_and_rest(write_tree: impl FnOnce(&mut Vec<u8>)) -> BehaviorGraph {
    let mut bytes = header(2);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Work"));
    write_u32(&mut bytes, 2);
    write_state(&mut bytes, "Work", Some("Tree"));
    write_state(&mut bytes, "Rest", None);
    write_u32(&mut bytes, 0);
    write_string(&mut bytes, "Tree");
    bytes.push(1);
    write_tree(&mut bytes);
    BehaviorGraph::from_runtime_bytes(&bytes).expect("the test graph reads")
}

fn header(regions: u32) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&crate::BEHAVIOR_GRAPH_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    write_string(&mut bytes, "Root");
    write_u32(&mut bytes, regions);
    bytes
}

fn write_state(bytes: &mut Vec<u8>, name: &str, body: Option<&str>) {
    write_string(bytes, name);
    write_u32(bytes, 0);
    write_u32(bytes, 0);
    write_u32(bytes, 0);
    write_optional_string(bytes, body);
    bytes.push(0);
}

/// A behavior tree node; `children` of them follow it.
fn node(bytes: &mut Vec<u8>, kind: BtNodeKind, leaf: Option<&str>, config: Option<&[u8]>, children: u32) {
    bytes.push(kind as u8);
    write_optional_string(bytes, leaf);
    bytes.push(ParallelPolicy::RequireAll as u8);
    bytes.push(AbortPolicy::None as u8);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    match config {
        Some(config) => {
            bytes.push(1);
            write_u32(bytes, config.len() as u32);
            bytes.extend_from_slice(config);
        }
        None => bytes.push(0),
    }
    write_u32(bytes, children);
}

fn task(bytes: &mut Vec<u8>, leaf: &str, config: Option<&[u8]>) {
    node(bytes, BtNodeKind::Task, Some(leaf), config, 0);
}

fn write_optional_string(bytes: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            bytes.push(1);
            write_string(bytes, value);
        }
        None => bytes.push(0),
    }
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Every asset is a behavior graph.
fn any_graph(_: AssetId) -> Result<String, String> {
    Ok("acacia.behavior.behaviorgraph".to_string())
}

/// One brain on a world, answered the way a script host answers one: every
/// managed condition false, every managed task running. It writes what it
/// sees to the owner's `Log`, after what the probes wrote.
struct Host {
    world: World,
    owner: Entity,
    instance: BehaviorInstance,
}

impl Host {
    fn new(graph: BehaviorGraph, set: &NativeTaskSet) -> Self {
        let tasks = set.bind(&graph, &any_graph).expect("the graph binds");
        let mut world = World::new();
        world.register_component::<Log>("Log");
        let owner = world.spawn();
        world.add_component(owner, Log::default());
        let instance = BehaviorInstance::new(BehaviorOwner::new(owner, 1, 1), BehaviorVm::new(graph)).with_tasks(tasks);
        Self { world, owner, instance }
    }

    fn tick(&mut self) -> LayerStatus {
        self.run(|instance| instance.vm_mut().begin_tick(0.25))
    }

    /// Runs `operation` to completion through the instance's native tasks.
    fn run(&mut self, operation: impl FnOnce(&mut BehaviorInstance) -> Result<VmYield, VmError>) -> LayerStatus {
        let Self { world, owner, instance } = self;
        let tasks = TaskWorld::immediate(WorldAccess::from_shared(world));
        let first = operation(instance);
        let mut next = instance.drive(&tasks, first).expect("the operation runs");
        loop {
            let (line, answer) = match next {
                VmYield::Complete(status) => return status,
                VmYield::Leaf(request) => {
                    let result = match request.kind {
                        LeafKind::Condition => LeafResult::Condition(false),
                        LeafKind::Task => LeafResult::Task(LayerStatus::Running),
                        LeafKind::Action => LeafResult::Action,
                    };
                    (
                        format!("host leaf {}", leaf_name(instance, request.index)),
                        Some(result),
                    )
                }
                VmYield::TaskExited(exit) => (
                    format!("host exit {} {:?}", leaf_name(instance, exit.index), exit.cause),
                    None,
                ),
                VmYield::Feedback(feedback) => (format!("host feedback {}", feedback.outcome.value), None),
                VmYield::StateChanged(_) => (String::from("host state"), None),
            };
            tasks.write::<Log>(*owner, move |log| log.0.push(line));
            let answered = match answer {
                Some(result) => instance.vm_mut().submit(result),
                None => instance.vm_mut().continue_event(),
            };
            next = instance.drive(&tasks, answered).expect("the operation continues");
        }
    }

    /// The probe's live activation, as the VM reports it.
    fn probe_execution(&self) -> ExecutionId {
        let inspection = self.instance.vm().inspect();
        let task = inspection.tasks.iter().find(|task| task.leaf == PROBE);
        task.expect("the probe runs").execution
    }

    /// What happened since the last call.
    fn take_log(&mut self) -> Vec<String> {
        let mut log = self.world.get_component_mut::<Log>(self.owner).expect("the owner logs");
        std::mem::take(&mut log.0)
    }
}

fn leaf_name(instance: &BehaviorInstance, index: u32) -> String {
    instance.vm().graph().required_leaves()[index as usize]
        .name()
        .to_string()
}
