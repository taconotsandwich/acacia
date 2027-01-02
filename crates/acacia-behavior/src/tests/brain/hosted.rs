//! A Rust brain in a world that runs behavior: the engine tasks of its graph,
//! the set that holds its instance, and either side going first.

use acacia_core::engine::EntityBits;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use acacia_app::{App, Time};
use acacia_core::__private::sync::Mutex;
use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_script_host::engine::world_access;

use super::*;
use crate::authoring::BehaviorTaskCatalog;
use crate::engine::{BehaviorTaskField, NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType};
use crate::script::{BehaviorClock, PausePolicy, TaskTarget};
use crate::{BehaviorPlugin, BehaviorRuntimeSet};

const WATCH: &str = "acacia.test.watch";

/// The label of the watch that reaches for the brain that runs it.
const REACHING: &str = "reaching";

/// What the engine task and the brain did, in order, and how many engine
/// tasks are alive.
#[derive(Clone, Default)]
struct Journal {
    lines: Arc<Mutex<Vec<String>>>,
    alive: Arc<AtomicI32>,
}

impl Resource for Journal {}

impl Journal {
    fn note(&self, line: String) {
        self.lines.lock().push(line);
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock())
    }

    fn alive(&self) -> i32 {
        self.alive.load(Ordering::Relaxed)
    }
}

/// How many ticks of watches the entity saw.
#[derive(Clone, Debug, Default, PartialEq, acacia_ecs::Component)]
struct Seen(u32);

/// An engine task that journals each hook and counts its ticks on its target.
struct Watch {
    label: String,
    target: u32,
    journal: Option<Journal>,
}

impl Watch {
    fn note(&self, line: &str) {
        if let Some(journal) = &self.journal {
            journal.note(format!("{line} {}", self.label));
        }
    }
}

impl NativeTask for Watch {
    fn enter(&mut self, context: &mut NativeTaskContext<'_, '_>) {
        let journal = context
            .world()
            .resource::<Journal>()
            .map(|journal| journal.clone())
            .expect("the world keeps a journal");
        journal.alive.fetch_add(1, Ordering::Relaxed);
        self.journal = Some(journal);
        let target = match context.target(self.target) {
            Some(entity) if entity == context.owner() => "its owner".to_string(),
            Some(entity) => format!("entity {}", entity.index()),
            None => "nobody".to_string(),
        };
        self.note(&format!("enter for {target}"));
    }

    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        self.note("tick");
        if self.label == REACHING {
            let brains = context.world().component::<BehaviorRuntimeSet>(context.owner());
            brains.expect("the owner's set holds the brain").iter().count();
        }
        if let Some(target) = context.target(self.target) {
            context.world().write::<Seen>(target, |seen| seen.0 += 1);
        }
        LayerStatus::Running
    }

    fn exit(&mut self, _: &mut NativeTaskContext<'_, '_>, cause: ExitCause) {
        self.note(&format!("exit {cause:?}"));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(journal) = &self.journal {
            journal.alive.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn watch_type() -> NativeTaskType {
    let fields = [
        BehaviorTaskField::string("Label", true, None),
        BehaviorTaskField::identifier("Target", false, 0),
    ];
    NativeTaskType::of_configured(
        WATCH,
        &fields,
        |reader| (reader.string("Label").unwrap_or_default(), reader.identifier("Target")),
        |(label, target)| Watch {
            label: label.clone(),
            target: *target,
            journal: None,
        },
    )
    .expect("the watch type declares")
    .with_write::<Seen>()
}

/// What a leaf does once, for the test that asks for it.
type During = fn(&mut AgentBrain<SentryLeaves>, &mut ScriptCtx<'_>) -> String;

/// A sentry's leaves: it reports beside its watch until it is told to rest.
#[derive(Clone, Default)]
struct SentryLeaves {
    resting: bool,
    during: Option<During>,
}

#[behavior_leaves]
impl SentryLeaves {
    #[condition("Resting")]
    fn resting(brain: &mut AgentBrain<Self>, _: &mut ScriptCtx<'_>) -> bool {
        brain.leaves().resting
    }

    #[task("Report")]
    fn report(brain: &mut AgentBrain<Self>, cx: &mut ScriptCtx<'_>) -> LayerStatus {
        if let Some(during) = brain.leaves_mut().during.take() {
            let line = during(brain, cx);
            note(cx, line);
        }
        LayerStatus::Running
    }
}

fn note(cx: &ScriptCtx<'_>, line: String) {
    cx.resource::<Journal>().expect("the world keeps a journal").note(line);
}

fn heard_exit(_: &mut AgentBrain<SentryLeaves>, cx: &mut ScriptCtx<'_>, args: &TaskExitEventArgs) {
    if args.task() == WATCH {
        note(cx, format!("heard {:?}", args.cause()));
    }
}

fn heard_feedback(_: &mut AgentBrain<SentryLeaves>, cx: &mut ScriptCtx<'_>, args: &FeedbackEventArgs) {
    note(cx, format!("heard feedback {} {}", args.kind().value(), args.value()));
}

/// A script that has the whole world in every callback.
#[script]
#[derive(Clone, Default)]
struct Sentry {
    brain: AgentBrain<SentryLeaves>,
}

impl Update for Sentry {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

impl OnEnable for Sentry {
    fn on_enable(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_enable(cx);
    }
}

impl OnDisable for Sentry {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_disable(cx);
    }
}

impl OnDestroy for Sentry {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_destroy(cx);
    }
}

/// A script that declares what its brain's engine task writes.
#[script(access(write(Seen), resource_read(Time, Journal)))]
#[derive(Clone, Default)]
struct Declared {
    brain: AgentBrain<SentryLeaves>,
}

impl Update for Declared {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

/// A script that only declares that it reads what its brain's engine task
/// writes.
#[script(access(read(Seen), resource_read(Time, Journal)))]
#[derive(Clone, Default)]
struct Undeclared {
    brain: AgentBrain<SentryLeaves>,
    refusals: Vec<String>,
}

impl Update for Undeclared {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let found = problems(self.brain.tick(cx, 0.5));
        self.refusals.extend(found.iter().map(|problem| format!("{problem:?}")));
    }
}

/// The sentry graph: `Guard` reports and runs an engine watch labelled
/// `label` for `target` side by side; a sentry that rests moves to `Rest`.
fn sentry_graph(label: &str, target: u32) -> Vec<u8> {
    let mut author = Author::with_catalog(BehaviorTaskCatalog::absent().with_native_tasks(&[watch_type()]));
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    let guard = author.initial_state(fsm, "Guard");
    let work = author.named(Keys::NODE_BT, guard, "Work");
    let both = author.add(Keys::NODE_PARALLEL, Some(work));
    let report = author.leaf(Keys::NODE_TASK, both, "Report");
    author.node_mut(report).order = Some(0);
    let watch = author.add(&format!("{}{WATCH}", Keys::TASK_KIND_PREFIX), Some(both));
    author.node_mut(watch).order = Some(1);
    author.set(watch, &field("Label"), text(label));
    author.set(watch, &field("Target"), GraphValue::U64(target.into()));
    let rest = author.named(Keys::NODE_STATE, fsm, "Rest");
    let resting = author.transition(guard, rest);
    author.set_edge(resting, Keys::PROPERTY_CONDITION, text("Resting"));
    let (output, _) = compile_with(&author.document, &[]);
    output.expect("the sentry graph compiles").bytes
}

/// A world of the behavior package, with the watch registered.
struct Post {
    harness: ScriptHarness,
    journal: Journal,
    node: Entity,
}

impl Post {
    /// A post whose first graph has a watch labelled `label` for `target`,
    /// and whose second has one labelled "gate" for it.
    fn new(label: &str, target: u32) -> Self {
        let mut app = App::new();
        app.add_plugin(BehaviorPlugin);
        app.world
            .resource_mut::<NativeTaskSet>()
            .register(watch_type())
            .expect("the watch type registers");
        app.world.register_component::<Seen>("Seen");
        let node = app.world.spawn();
        app.world.add_component(node, Seen::default());
        let mut harness = ScriptHarness::from_app(app);
        harness.insert_resource(asset_server(&[
            (FIRST, sentry_graph(label, target)),
            (SECOND, sentry_graph("gate", target)),
        ]));
        let journal = Journal::default();
        harness.insert_resource(journal.clone());
        Self { harness, journal, node }
    }

    /// The post with a sentry on its node that runs the first graph.
    fn manned(label: &str, target: u32) -> Self {
        let mut post = Self::new(label, target);
        post.harness.attach(post.node, Sentry::default());
        post.sentry(|brain, cx| {
            brain.on_task_exit(heard_exit);
            brain.on_feedback(heard_feedback);
            brain
                .set_graph(cx, AssetRef::new(FIRST), false)
                .expect("the sentry binds its graph");
        });
        post
    }

    /// The post once its sentry's watch runs.
    fn watching(label: &str) -> Self {
        let mut post = Self::manned(label, 0);
        post.harness.update();
        post.harness.update();
        assert_eq!(
            post.journal.take(),
            [format!("enter for its owner {label}"), format!("tick {label}")]
        );
        post
    }

    fn sentry<R>(&mut self, run: impl FnOnce(&mut AgentBrain<SentryLeaves>, &mut ScriptCtx<'_>) -> R) -> R {
        self.harness
            .script::<Sentry, _>(self.node, |sentry, cx| run(&mut sentry.brain, cx))
    }

    /// Updates once and returns what happened.
    fn update(&mut self) -> Vec<String> {
        self.harness.update();
        self.journal.take()
    }

    /// How many instances the node's set holds, or `None` without a set.
    fn held(&mut self) -> Option<usize> {
        let node = self.node;
        self.harness.ctx(node, |cx| {
            world_access(cx)
                .get_component::<BehaviorRuntimeSet>(node)
                .map(|brains| brains.len())
        })
    }

    fn seen(&mut self, node: Entity) -> u32 {
        self.harness.ctx(node, |cx| cx.get::<Seen>().map_or(0, |seen| seen.0))
    }
}

#[test]
fn an_engine_task_runs_beside_the_leaves_of_a_rust_brain() {
    let mut post = Post::watching("post");
    assert_eq!(post.held(), Some(1));
    assert_eq!(post.update(), ["tick post"]);
    let node = post.node;
    assert_eq!(post.seen(node), 2);

    post.sentry(|brain, _| brain.leaves_mut().resting = true);
    assert_eq!(post.update(), ["tick post", "exit Preempted post", "heard Preempted"]);
    assert_eq!(post.journal.alive(), 0);
    let state = post.sentry(|brain, _| brain.current_state().map(str::to_string));
    assert_eq!(state.as_deref(), Some("Rest"));
}

#[test]
fn the_set_holds_the_instance_under_the_attachment_of_its_script() {
    let mut post = Post::watching("post");
    let node = post.node;
    let (owner, attachment) = post.harness.script::<Sentry, _>(node, |_, cx| {
        let brains = world_access(cx)
            .get_component::<BehaviorRuntimeSet>(node)
            .expect("the node holds a brain");
        let owner = brains.iter().next().map(|(_, brain)| brain.owner());
        (owner, acacia_script_host::engine::script_attachment(cx))
    });

    let (script_type, identity) = attachment.expect("the sentry is attached");
    let expected = crate::BehaviorOwner::new(node, script_type.value(), identity);
    assert_eq!(owner, Some(expected));
}

#[test]
fn each_end_of_a_rust_brain_ends_its_engine_task_once() {
    let mut replaced = Post::watching("post");
    replaced.sentry(|brain, cx| {
        brain
            .set_graph(cx, AssetRef::new(SECOND), false)
            .expect("the sentry binds the replacement");
    });
    assert_eq!(replaced.update(), ["exit Replaced post", "heard Replaced"]);
    assert_eq!(replaced.update(), ["enter for its owner gate", "tick gate"]);
    assert_eq!(replaced.held(), Some(1));

    let mut stopped = Post::watching("post");
    stopped.sentry(|brain, cx| brain.stop(cx).expect("the brain stops"));
    assert_eq!(stopped.journal.take(), ["exit Cancelled post", "heard Cancelled"]);

    let mut disabled = Post::watching("post");
    disabled.sentry(|_, cx| cx.set_script_enabled(false));
    assert_eq!(disabled.journal.take(), ["exit Disabled post", "heard Disabled"]);

    let mut ended = Post::watching("post");
    ended.sentry(|brain, cx| brain.on_destroy(cx));
    assert_eq!(ended.journal.take(), ["exit Cancelled post", "heard Cancelled"]);
    assert_eq!(ended.held(), None, "a set its last brain left goes too");

    let mut destroyed = Post::watching("post");
    destroyed.harness.destroy(destroyed.node);
    assert_eq!(destroyed.journal.take(), ["exit Disabled post", "heard Disabled"]);

    for post in [replaced, stopped, disabled, ended, destroyed] {
        let running = i32::from(post.journal.take().is_empty() && post.journal.alive() == 1);
        assert_eq!(post.journal.alive(), running);
    }
}

#[test]
fn a_brain_that_drops_first_leaves_its_instance_to_the_entity() {
    let mut post = Post::watching("post");

    post.sentry(|brain, _| drop(std::mem::take(brain)));
    assert_eq!((post.held(), post.journal.alive()), (Some(1), 1));
    assert!(post.journal.take().is_empty(), "a dropped brain ends nothing");

    post.harness.destroy(post.node);
    assert_eq!(post.journal.alive(), 0);
}

#[test]
fn a_brain_outlives_the_entity_that_held_its_instance() {
    let mut post = Post::watching("post");
    let mut brain = post.sentry(|brain, _| std::mem::take(brain));
    post.harness.destroy(post.node);

    assert_eq!(post.journal.alive(), 1);
    assert_eq!(brain.phase(), ExecutionPhase::Active);
    assert_eq!(brain.current_state(), Some("Guard"));
    let stranger = post.harness.spawn();
    post.harness
        .ctx(stranger, |cx| brain.stop(cx))
        .expect("the brain stops without its entity");
    assert_eq!(post.journal.take(), ["exit Cancelled post", "heard Cancelled"]);
    drop(brain);
    assert_eq!(post.journal.alive(), 0);
}

#[test]
fn a_brain_opened_by_the_callback_that_destroys_its_entity_is_held_nowhere() {
    let mut post = Post::new("post", 0);
    let node = post.node;
    post.harness.attach(node, Sentry::default());

    post.sentry(|brain, cx| {
        cx.destroy(node);
        brain
            .set_graph(cx, AssetRef::new(FIRST), false)
            .expect("the sentry binds its graph");
    });

    assert!(post.update().is_empty());
    assert_eq!(post.journal.alive(), 0);
}

#[test]
fn a_leaf_posts_feedback_to_its_own_brain() {
    let mut post = Post::watching("post");
    post.sentry(|brain, _| {
        brain.leaves_mut().during = Some(|brain, _| {
            let own = brain.leaf_execution().expect("a task leaf has an activation");
            format!("posted {:?}", brain.post_feedback(own, FeedbackKind::new(4), 7))
        });
    });

    assert_eq!(post.update(), ["posted Queued", "tick post"]);
    assert_eq!(post.update(), ["heard feedback 4 7", "tick post"]);
}

#[test]
fn a_leaf_replaces_the_graph_of_its_own_brain() {
    let mut post = Post::watching("post");
    post.sentry(|brain, _| {
        brain.leaves_mut().during = Some(|brain, cx| {
            let asked = brain.set_graph(cx, AssetRef::new(SECOND), false);
            format!("asked {asked:?} in {:?}", brain.current_state())
        });
    });

    assert_eq!(post.update(), ["asked Ok(()) in Some(\"Guard\")", "tick post"]);
    assert_eq!(post.update(), ["exit Replaced post", "heard Replaced"]);
    assert_eq!(post.update(), ["enter for its owner gate", "tick gate"]);
}

#[cfg(feature = "inspection")]
#[test]
fn a_brain_is_inspected_while_it_answers_a_leaf() {
    use crate::inspection::{BehaviorRecord, identified_records};

    let mut post = Post::watching("post");
    post.sentry(|brain, _| {
        brain.leaves_mut().during = Some(|_, cx| {
            let brains = world_access(cx)
                .get_component::<BehaviorRuntimeSet>(cx.entity())
                .expect("the node holds the brain");
            let mut running: Vec<String> = brains
                .iter()
                .flat_map(|(id, brain)| identified_records(id.value(), &brain.vm().inspect()))
                .filter_map(|identified| match identified.record {
                    BehaviorRecord::Task { leaf, .. } => Some(leaf),
                    _ => None,
                })
                .collect();
            running.sort();
            format!("inspected {}", running.join(" and "))
        });
    });

    assert_eq!(post.update(), ["inspected Report and acacia.test.watch", "tick post"]);
}

#[test]
fn an_engine_task_that_reaches_for_its_own_brain_panics_and_frees_it() {
    let mut post = Post::manned(REACHING, 0);
    post.sentry(|brain, _| {
        brain
            .configure_clock(BehaviorClock::Manual, 1, PausePolicy::Freeze)
            .expect("the clock is free");
    });
    post.sentry(|brain, cx| brain.tick(cx, 0.5).expect("the first tick enters the state"));

    let raised = post.sentry(|brain, cx| catch_unwind(AssertUnwindSafe(|| brain.tick(cx, 0.5))).map(|_| ()));

    let raised = raised.expect_err("the second lock is refused");
    let message = raised.downcast_ref::<String>().map_or("", String::as_str);
    let message = raised.downcast_ref::<&str>().copied().unwrap_or(message);
    assert!(
        message.starts_with("a behavior brain was used while it runs an operation"),
        "{message}"
    );
    assert_eq!(post.sentry(|brain, _| brain.phase()), ExecutionPhase::Active);
}

/// The target the watches below name.
const RALLY: TaskTarget = TaskTarget::new(7);

#[test]
fn a_bound_target_reaches_the_engine_tasks_of_every_execution_and_graph() {
    let mut post = Post::new("post", RALLY.value());
    let flag = post.harness.spawn();
    post.harness.attach(post.node, Sentry::default());
    post.sentry(|brain, cx| {
        brain.bind_target(RALLY, flag).expect("a named target binds");
        brain
            .set_graph(cx, AssetRef::new(FIRST), false)
            .expect("the sentry binds its graph");
    });
    let entered = |label: &str| {
        [
            format!("enter for entity {} {label}", flag.index()),
            format!("tick {label}"),
        ]
    };

    assert!(post.update().is_empty());
    assert_eq!(post.update(), entered("post"));

    post.sentry(|brain, cx| brain.reset(cx).expect("the brain restarts"));
    assert_eq!(post.journal.take(), ["exit Reset post"]);
    assert!(post.update().is_empty());
    assert_eq!(post.update(), entered("post"));

    post.sentry(|brain, cx| {
        brain
            .set_graph(cx, AssetRef::new(SECOND), false)
            .expect("the sentry binds the replacement");
    });
    assert_eq!(post.update(), ["exit Replaced post"]);
    assert_eq!(post.update(), entered("gate"));

    post.sentry(|brain, cx| {
        brain.unbind_target(RALLY).expect("a named target unbinds");
        brain.reset(cx).expect("the brain restarts");
    });
    post.update();
    assert_eq!(post.update(), ["enter for nobody gate", "tick gate"]);

    let node = post.node;
    post.sentry(|brain, cx| {
        brain.bind_target(RALLY, node).expect("a named target binds again");
        brain.reset(cx).expect("the brain restarts");
    });
    post.update();
    assert_eq!(post.update(), ["enter for its owner gate", "tick gate"]);
}

#[test]
fn a_clone_of_a_brain_starts_without_its_targets_or_its_execution() {
    let mut post = Post::manned("post", RALLY.value());
    let node = post.node;
    let copy = post.harness.spawn();
    post.harness.attach(copy, Sentry::default());
    let brain = post.sentry(|brain, _| {
        brain.bind_target(RALLY, node).expect("a named target binds");
        brain.clone()
    });
    post.harness.script::<Sentry, _>(copy, |sentry, _| sentry.brain = brain);

    post.update();
    let mut entered = post.update();
    entered.sort();
    assert_eq!(
        entered,
        [
            "enter for its owner post",
            "enter for nobody post",
            "tick post",
            "tick post"
        ]
    );
}

#[test]
fn the_default_target_is_the_owner_and_cannot_be_bound() {
    let mut brain = AgentBrain::<SentryLeaves>::default();
    let anyone = acacia_ecs::World::new().spawn();
    assert_eq!(TaskTarget::default(), TaskTarget::new(0));
    for refused in [
        brain.bind_target(TaskTarget::default(), anyone),
        brain.unbind_target(TaskTarget::default()),
    ] {
        assert!(matches!(refused, Err(AgentBrainError::InvalidTarget)), "{refused:?}");
    }
}

#[test]
fn a_declared_script_runs_the_engine_tasks_whose_writes_it_names() {
    let mut post = Post::new("post", 0);
    let node = post.node;
    post.harness.attach(node, Declared::default());
    post.harness.script::<Declared, _>(node, |declared, cx| {
        declared
            .brain
            .set_graph(cx, AssetRef::new(FIRST), false)
            .expect("the script binds its graph");
    });

    assert!(post.update().is_empty());
    assert_eq!(post.update(), ["enter for its owner post", "tick post"]);
    assert_eq!(post.seen(node), 1);
}

#[test]
fn a_declared_script_is_refused_an_engine_task_that_writes_what_it_does_not_name() {
    let mut post = Post::new("post", 0);
    let node = post.node;
    post.harness.attach(node, Undeclared::default());
    post.harness.script::<Undeclared, _>(node, |undeclared, cx| {
        let brain = &mut undeclared.brain;
        brain
            .configure_clock(BehaviorClock::Manual, 1, PausePolicy::Freeze)
            .expect("the clock is free");
        brain
            .set_graph(cx, AssetRef::new(FIRST), false)
            .expect("a lifecycle callback has the whole world");
    });

    assert!(post.update().is_empty());

    let refusals = post
        .harness
        .script::<Undeclared, _>(node, |undeclared, _| std::mem::take(&mut undeclared.refusals));
    assert_eq!(refusals, [format!("(UndeclaredWrite, {WATCH:?}, None)")]);
    assert_eq!(post.journal.alive(), 0);
}

#[test]
fn a_world_without_the_behavior_package_refuses_an_engine_task() {
    let mut harness = harness_serving(&[(FIRST, sentry_graph("post", 0))]);
    let node = harness.spawn();
    harness.attach(node, Sentry::default());

    let refused = harness.script::<Sentry, _>(node, |sentry, cx| {
        sentry.brain.set_graph(cx, AssetRef::new(FIRST), false)
    });

    assert_eq!(problems(refused), [(Kind::MissingTaskType, WATCH.to_string(), None)]);
}
