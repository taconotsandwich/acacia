//! A scene whose animators run the animation runtime's own systems, the
//! graphs of task nodes the tests run on it, and the brains that run them as
//! a script host does: each evaluation's writes are deferred, applied after
//! it, and then the app steps one frame.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use acacia_app::{App, MinimalPlugins, Time};
use acacia_behavior::engine::{
    NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType, TaskCommand, TaskWorld,
    behavior_graph_from_runtime_bytes,
};
use acacia_behavior::script::BehaviorTaskField;
use acacia_behavior::{
    AbortPolicy, BEHAVIOR_GRAPH_VERSION, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorPlugin, BehaviorVm,
    BtNodeKind, ExitCause, LayerStatus, ParallelPolicy, VmError, VmYield,
};
use acacia_core::playback::PlaybackResult;
use acacia_core::{Asset, AssetId, AssetState, Entity};
use acacia_ecs::{Component, WorldAccess};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, TomlCatalog};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Metadata, Subscriber};

use crate::BehaviorAnimationPlugin;
use crate::playback::{TaskPlayback, keyed};

/// What one brain evaluation covers, and how far the app steps after it.
pub(super) const FRAME: f32 = 0.25;
/// The playback key the tests name.
pub(super) const KEY: u32 = 1;

const PROBE: &str = "acacia.test.key";

/// One failure an animation task logged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Failure {
    pub(super) task: String,
    pub(super) kind: String,
    pub(super) message: String,
}

impl Visit for Failure {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "task" {
            self.task = value.to_string();
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "kind" => self.kind = format!("{value:?}"),
            "message" => self.message = format!("{value:?}"),
            _ => {}
        }
    }
}

/// Keeps every error this crate logs on the thread it is the default on.
struct FailureLog(Arc<Mutex<Vec<Failure>>>);

impl Subscriber for FailureLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() == Level::ERROR
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let metadata = event.metadata();
        if *metadata.level() == Level::ERROR && metadata.target().starts_with(env!("CARGO_CRATE_NAME")) {
            let mut failure = Failure::default();
            event.record(&mut failure);
            self.0.lock().expect("the failure log").push(failure);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// What a key held when the probe read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeyState {
    pub(super) current: Option<TaskPlayback>,
    pub(super) last: PlaybackResult,
    pub(super) held_by_task: bool,
}

/// What the key probe read, on the brain's owner.
#[derive(Clone, Debug, Default, PartialEq, Eq, acacia_ecs::Component)]
struct KeyLog(Vec<KeyState>);

/// Reads the playback under its key, as a later task would, and succeeds.
struct KeyProbe(u32);

impl NativeTask for KeyProbe {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let world = context.world();
        let owner = context.owner();
        let keyed = keyed(context.state_mut(), self.0);
        let state = KeyState {
            last: keyed.read(world),
            current: keyed.current,
            held_by_task: keyed.held_by_task,
        };
        world.write::<KeyLog>(owner, move |log| log.0.push(state));
        LayerStatus::Success
    }
}

/// An app with the animation runtimes of the build and every animation task
/// type, and the failures its tasks log.
pub(super) struct Scene {
    pub(super) app: App,
    failures: Arc<Mutex<Vec<Failure>>>,
    _log: DefaultGuard,
}

impl Scene {
    pub(super) fn new() -> Self {
        let failures = Arc::new(Mutex::new(Vec::new()));
        let log = tracing::subscriber::set_default(FailureLog(failures.clone()));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        #[cfg(feature = "animation2d")]
        super::sprite_scene::install(&mut app);
        #[cfg(feature = "animation3d")]
        app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
        app.add_plugin(BehaviorPlugin);
        app.add_plugin(BehaviorAnimationPlugin::new(|_| true));
        app.world.register_component::<KeyLog>("KeyLog");
        app.world
            .resource_mut::<NativeTaskSet>()
            .register(
                NativeTaskType::of_configured(
                    PROBE,
                    &[BehaviorTaskField::identifier("Key", true, 0)],
                    |reader| reader.identifier("Key"),
                    |key| KeyProbe(*key),
                )
                .expect("the probe declares"),
            )
            .expect("the probe registers");
        app.run_once();
        Self {
            app,
            failures,
            _log: log,
        }
    }

    pub(super) fn spawn(&mut self) -> Entity {
        self.app.world.spawn()
    }

    /// Runs one frame of the app's systems, `seconds` after the last.
    pub(super) fn step(&mut self, seconds: f32) {
        acacia_app::engine::TimeState::of_mut(self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(seconds);
        self.app.update();
    }

    /// Every failure logged since the last call.
    pub(super) fn failures(&mut self) -> Vec<Failure> {
        std::mem::take(&mut *self.failures.lock().expect("the failure log"))
    }

    /// The kinds of every failure logged since the last call.
    pub(super) fn failure_kinds(&mut self) -> Vec<String> {
        self.failures().into_iter().map(|failure| failure.kind).collect()
    }

    /// What `read` reads of `entity`'s `C`.
    pub(super) fn read<C: Component, R>(&self, entity: Entity, read: impl FnOnce(&C) -> R) -> R {
        read(
            &self
                .app
                .world
                .get_component::<C>(entity)
                .expect("the entity has the component"),
        )
    }

    /// Changes `entity`'s `C` as a direct script call would.
    pub(super) fn write<C: Component>(&mut self, entity: Entity, write: impl FnOnce(&mut C)) {
        let mut component = self
            .app
            .world
            .get_component_mut::<C>(entity)
            .expect("the entity has the component");
        write(&mut component);
    }

    pub(super) fn server(&mut self) -> &mut AssetServer {
        self.app.world.resource_mut::<AssetServer>()
    }

    /// Catalogs `id` under `type_name`, so references to it resolve.
    fn catalog(&mut self, id: AssetId, type_name: &str, extension: &str) {
        let catalog = format!(
            "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
             [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
             content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{id}.{extension}\"]\n"
        );
        self.server()
            .add_catalog(TomlCatalog::from_toml(&catalog).expect("the catalog reads"));
    }

    /// Loads `bytes` as a new asset of `T`, cataloged so references to it
    /// resolve.
    pub(super) fn load<T: Asset>(&mut self, extension: &str, bytes: &[u8]) -> AssetId {
        let id = AssetId::new();
        self.catalog(id, T::TYPE_NAME, extension);
        let server = self.server();
        let handle = server.load_from_bytes::<T>(id, bytes);
        server.process_dependencies();
        assert_eq!(handle.state(), AssetState::Loaded, "the fixture asset loads");
        id
    }

    /// A cataloged asset of `T` whose content is nowhere: references to it
    /// resolve, and loading it fails.
    pub(super) fn unloadable<T: Asset>(&mut self) -> AssetId {
        let id = AssetId::new();
        self.catalog(id, T::TYPE_NAME, "acaciadata");
        id
    }
}

/// A configuration value, by the kind the wire format gives it.
#[derive(Clone, Debug)]
pub(super) enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Text(String),
    Choice(&'static str),
    Asset(AssetId),
    Id(u32),
}

/// One typed task node and its configuration.
#[derive(Clone, Debug)]
pub(super) struct Task {
    id: &'static str,
    fields: Vec<(&'static str, Value)>,
}

impl Task {
    pub(super) fn new(id: &'static str) -> Self {
        Self { id, fields: Vec::new() }
    }

    pub(super) fn id(&self) -> &'static str {
        self.id
    }

    /// The task with `field` set to `value`.
    pub(super) fn with(mut self, field: &'static str, value: Value) -> Self {
        self.fields.retain(|(name, _)| *name != field);
        self.fields.push((field, value));
        self
    }

    /// The configuration bytes, fields in byte order of their names.
    fn config(&self) -> Vec<u8> {
        let mut fields = self.fields.clone();
        fields.sort_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));
        let mut bytes = (fields.len() as u32).to_le_bytes().to_vec();
        for (name, value) in fields {
            write_string(&mut bytes, name);
            match value {
                Value::Bool(value) => {
                    bytes.push(1);
                    bytes.push(u8::from(value));
                }
                Value::Int(value) => {
                    bytes.push(2);
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Value::Float(value) => {
                    bytes.push(3);
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Value::Text(text) => {
                    bytes.push(4);
                    write_string(&mut bytes, &text);
                }
                Value::Choice(member) => {
                    bytes.push(5);
                    write_string(&mut bytes, member);
                }
                Value::Asset(asset) => {
                    bytes.push(6);
                    bytes.extend_from_slice(asset.value().as_bytes());
                }
                Value::Id(id) => {
                    bytes.push(7);
                    bytes.extend_from_slice(&id.to_le_bytes());
                }
            }
        }
        bytes
    }
}

/// A behavior tree node.
#[derive(Clone, Debug)]
pub(super) enum Node {
    Task(Task),
    Sequence(Vec<Node>),
    Parallel(ParallelPolicy, Vec<Node>),
}

impl From<Task> for Node {
    fn from(task: Task) -> Self {
        Self::Task(task)
    }
}

pub(super) fn sequence(children: impl IntoIterator<Item = Node>) -> Node {
    Node::Sequence(children.into_iter().collect())
}

pub(super) fn parallel(policy: ParallelPolicy, children: impl IntoIterator<Item = Node>) -> Node {
    Node::Parallel(policy, children.into_iter().collect())
}

impl Node {
    fn write(&self, bytes: &mut Vec<u8>) {
        let (kind, policy, task, children): (BtNodeKind, ParallelPolicy, Option<&Task>, &[Node]) = match self {
            Self::Task(task) => (BtNodeKind::Task, ParallelPolicy::RequireAll, Some(task), &[]),
            Self::Sequence(children) => (BtNodeKind::Sequence, ParallelPolicy::RequireAll, None, children),
            Self::Parallel(policy, children) => (BtNodeKind::Parallel, *policy, None, children),
        };
        bytes.push(kind as u8);
        match task {
            Some(task) => {
                bytes.push(1);
                write_string(bytes, task.id);
            }
            None => bytes.push(0),
        }
        bytes.push(policy as u8);
        bytes.push(AbortPolicy::None as u8);
        bytes.extend_from_slice(&(-1_i32).to_le_bytes());
        bytes.extend_from_slice(&0_f32.to_le_bytes());
        match task {
            Some(task) => {
                let config = task.config();
                bytes.push(1);
                write_u32(bytes, config.len() as u32);
                bytes.extend_from_slice(&config);
            }
            None => bytes.push(0),
        }
        write_u32(bytes, children.len() as u32);
        for child in children {
            child.write(bytes);
        }
    }
}

/// A graph whose root region is the tree `root`, run again each time it
/// ends, as a graph builder makes one by default.
pub(super) fn graph(root: &Node) -> BehaviorGraph {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&BEHAVIOR_GRAPH_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    write_string(&mut bytes, "Root");
    write_u32(&mut bytes, 1);
    write_string(&mut bytes, "Root");
    bytes.push(1);
    root.write(&mut bytes);
    behavior_graph_from_runtime_bytes(&bytes).expect("the test graph reads")
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// Binds `graph` against the scene's task types, or says what refused it.
pub(super) fn bind(
    scene: &Scene,
    graph: &BehaviorGraph,
) -> Result<acacia_behavior::engine::NativeTaskBindings, String> {
    let world = &scene.app.world;
    let server = world
        .get_resource::<AssetServer>()
        .expect("the scene has an asset server");
    let asset_type = |id: AssetId| {
        server
            .type_name_for_id(id)
            .ok_or_else(|| format!("asset {id} is not cataloged"))
    };
    let set = world
        .get_resource::<NativeTaskSet>()
        .expect("the scene has native tasks");
    set.bind(graph, &asset_type).map_err(|error| error.to_string())
}

/// One brain on an owner, run the way a script host runs one.
pub(super) struct Brain {
    pub(super) owner: Entity,
    instance: BehaviorInstance,
    /// How every task activation that ended did.
    pub(super) exits: Vec<ExitCause>,
}

impl Brain {
    pub(super) fn new(scene: &mut Scene, owner: Entity, root: impl Into<Node>) -> Self {
        let graph = graph(&root.into());
        let tasks = bind(scene, &graph).expect("the graph binds");
        if scene.app.world.get_component::<KeyLog>(owner).is_none() {
            scene.app.world.add_component(owner, KeyLog::default());
        }
        let instance = BehaviorInstance::new(BehaviorOwner::new(owner, 1, 1), BehaviorVm::new(graph)).with_tasks(tasks);
        Self {
            owner,
            instance,
            exits: Vec::new(),
        }
    }

    /// Binds the task target `target` to `entity`.
    pub(super) fn bind_target(&mut self, target: u32, entity: Entity) {
        let target = std::num::NonZeroU32::new(target).expect("a bound target is not the owner");
        self.instance.bind_target(target, entity);
    }

    #[cfg(feature = "animation2d")]
    pub(super) fn unbind_target(&mut self, target: u32) {
        let target = std::num::NonZeroU32::new(target).expect("a bound target is not the owner");
        self.instance.unbind_target(target);
    }

    /// Runs `operation` and every event it raises with the tasks' writes
    /// deferred, then applies the writes. The status it ends with.
    fn evaluate(
        &mut self,
        scene: &mut Scene,
        operation: impl FnOnce(&mut BehaviorInstance) -> Result<VmYield, VmError>,
    ) -> LayerStatus {
        let commands: RefCell<Vec<TaskCommand>> = RefCell::new(Vec::new());
        let status = {
            let sink = |command: TaskCommand| commands.borrow_mut().push(command);
            let world = TaskWorld::deferred(WorldAccess::from_shared(&scene.app.world), &sink);
            let first = operation(&mut self.instance);
            let mut next = self.instance.drive(&world, first).expect("the operation runs");
            loop {
                match next {
                    VmYield::Complete(status) => break status,
                    VmYield::TaskExited(exit) => self.exits.push(exit.cause),
                    VmYield::Feedback(_) | VmYield::StateChanged(_) => {}
                    VmYield::Leaf(request) => panic!("leaf {} reached the host", request.index),
                }
                let answered = self.instance.vm_mut().continue_event();
                next = self.instance.drive(&world, answered).expect("the operation continues");
            }
        };
        for command in commands.take() {
            command(&mut scene.app.world);
        }
        status
    }

    /// An evaluation of `FRAME` seconds, its writes applied.
    pub(super) fn tick(&mut self, scene: &mut Scene) -> LayerStatus {
        self.evaluate(scene, |instance| instance.vm_mut().begin_tick(FRAME))
    }

    /// One frame: an evaluation of `FRAME` seconds, then the app's step.
    pub(super) fn frame(&mut self, scene: &mut Scene) -> LayerStatus {
        let status = self.tick(scene);
        scene.step(FRAME);
        status
    }

    /// Frames until the tree ends.
    pub(super) fn run_to_end(&mut self, scene: &mut Scene) -> LayerStatus {
        for _ in 0..100 {
            let status = self.frame(scene);
            if status != LayerStatus::Running {
                return status;
            }
        }
        panic!("the behavior kept running");
    }

    /// Frames until `reached` holds, and the status of the last.
    #[cfg(feature = "animation3d")]
    pub(super) fn run_until(&mut self, scene: &mut Scene, reached: impl Fn(&Scene) -> bool) -> LayerStatus {
        let mut status = LayerStatus::Running;
        for _ in 0..100 {
            if reached(scene) {
                return status;
            }
            status = self.frame(scene);
        }
        panic!("the behavior never got there");
    }

    /// Stops the behavior, then lets the app step without time passing.
    pub(super) fn stop(&mut self, scene: &mut Scene) {
        self.evaluate(scene, |instance| instance.vm_mut().begin_stop(ExitCause::Cancelled));
        scene.step(0.0);
    }

    /// What `key` holds once nothing runs, read by a task of a graph the
    /// brain swaps to, which shares the brain's task state.
    pub(super) fn key(&mut self, scene: &mut Scene, key: u32) -> KeyState {
        assert!(
            self.instance.vm().inspect().tasks.is_empty(),
            "a key is read once nothing runs"
        );
        let probe = graph(&Task::new(PROBE).with("Key", Value::Id(key)).into());
        let tasks = bind(scene, &probe).expect("the probe binds");
        self.evaluate(scene, |instance| instance.begin_swap(probe, false, tasks));
        self.evaluate(scene, |instance| instance.vm_mut().begin_tick(0.0));
        scene.read(self.owner, |log: &KeyLog| {
            *log.0.last().expect("the probe read the key")
        })
    }
}

/// The key's last result once nothing runs.
pub(super) fn last_result(scene: &mut Scene, brain: &mut Brain, key: u32) -> PlaybackResult {
    brain.key(scene, key).last
}

/// Shared names for a task's choice members.
pub(super) const WHEN_STARTED: Value = Value::Choice("WhenStarted");
pub(super) const WAIT: Value = Value::Choice("Wait");
