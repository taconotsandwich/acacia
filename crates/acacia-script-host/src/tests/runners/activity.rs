// ---- Fixtures: a deferred node toggle fires its subtree's transitions -------

std::thread_local! {
    /// The callback trace the activity tests read back, with the node each
    /// callback ran on. The exclusive runners dispatch on the calling thread,
    /// so a per-thread log keeps concurrently running tests apart.
    static ACTIVITY_LOG: core::cell::RefCell<Vec<(&'static str, Entity)>> =
        const { core::cell::RefCell::new(Vec::new()) };
    /// The node toggle `ActivityToggler` issues from its next `Update`.
    static ACTIVITY_REQUEST: core::cell::Cell<Option<(Entity, bool)>> =
        const { core::cell::Cell::new(None) };
}

fn log_activity(event: &'static str, node: Entity) {
    ACTIVITY_LOG.with(|log| log.borrow_mut().push((event, node)));
}

fn take_activity_log() -> Vec<(&'static str, Entity)> {
    ACTIVITY_LOG.with(|log| log.take())
}

/// Issues the requested `set_enabled` from its `Update` and logs its
/// `LateUpdate`, which opens the frame's late pass.
#[derive(Default, Clone)]
struct ActivityToggler;
nofields!(ActivityToggler);

impl Update for ActivityToggler {
    fn update(&mut self, cx: &mut ScriptCtx) {
        log_activity("toggler.update", cx.entity());
        if let Some((node, active)) = ACTIVITY_REQUEST.with(|request| request.take()) {
            cx.set_enabled(node, active);
        }
    }
}
impl LateUpdate for ActivityToggler {
    fn late_update(&mut self, cx: &mut ScriptCtx) {
        log_activity("toggler.late", cx.entity());
    }
}

/// A script that logs its transitions and its `LateUpdate` under `$tag`.
macro_rules! activity_probe {
    ($ty:ident, $enable:literal, $disable:literal, $late:literal) => {
        #[derive(Default, Clone)]
        struct $ty;
        nofields!($ty);

        impl OnEnable for $ty {
            fn on_enable(&mut self, cx: &mut ScriptCtx) {
                log_activity($enable, cx.entity());
            }
        }
        impl OnDisable for $ty {
            fn on_disable(&mut self, cx: &mut ScriptCtx) {
                log_activity($disable, cx.entity());
            }
        }
        impl LateUpdate for $ty {
            fn late_update(&mut self, cx: &mut ScriptCtx) {
                log_activity($late, cx.entity());
            }
        }
    };
}

activity_probe!(ActivityFirst, "first.enable", "first.disable", "first.late");
activity_probe!(
    ActivitySecond,
    "second.enable",
    "second.disable",
    "second.late"
);

/// A toggler node `t`, a parent `p` with child `c` that each carry
/// `ActivityFirst` then `ActivitySecond`, and an unrelated node `o` with
/// `ActivityFirst`, spawned in that order. Types run toggler, first, second.
/// Every script is attached, started and lifecycle-active, the log is empty.
struct ActivityScene {
    world: World,
    registry: Arc<crate::registry::NativeScriptRegistry>,
    t: Entity,
    p: Entity,
    c: Entity,
    o: Entity,
}

fn activity_scene() -> ActivityScene {
    let mut records = [
        record!(ActivityToggler, "test_game::ActivityToggler"),
        record!(ActivityFirst, "test_game::ActivityFirst"),
        record!(ActivitySecond, "test_game::ActivitySecond"),
    ];
    records[0].execution_order = -1;
    records[2].execution_order = 1;
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_activity_observer(&mut world, Arc::clone(&registry));

    world.register_component::<acacia_ecs::Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    let [t, p, c, o] = [(); 4].map(|()| world.spawn());
    world.set_parent(c, p);
    stage(&mut world, t, &[("test_game::ActivityToggler", b"", true)]);
    for node in [p, c] {
        stage(
            &mut world,
            node,
            &[
                ("test_game::ActivityFirst", b"", true),
                ("test_game::ActivitySecond", b"", true),
            ],
        );
    }
    stage(&mut world, o, &[("test_game::ActivityFirst", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        6
    );
    run_native_update(&mut world, &registry);
    run_native_late_update(&mut world, &registry);
    take_activity_log();
    ActivityScene {
        world,
        registry,
        t,
        p,
        c,
        o,
    }
}

/// Run one frame's update and late-update passes with `toggle` requested from
/// the toggler's `Update`, returning the next pass head's transition count.
fn activity_frame(scene: &mut ActivityScene, toggle: (Entity, bool)) -> usize {
    ACTIVITY_REQUEST.with(|request| request.set(Some(toggle)));
    run_native_update(&mut scene.world, &scene.registry);
    run_native_late_update(&mut scene.world, &scene.registry);
    let head = run_native_update(&mut scene.world, &scene.registry).transitioned;
    run_native_late_update(&mut scene.world, &scene.registry);
    head
}

#[test]
fn set_enabled_false_in_update_fires_on_disable_across_the_subtree_by_execution_order_then_entity_index_before_late_update(
) {
    let mut scene = activity_scene();
    let (t, p, c, o) = (scene.t, scene.p, scene.c, scene.o);

    let head = activity_frame(&mut scene, (p, false));
    assert_eq!(
        take_activity_log(),
        vec![
            ("toggler.update", t),
            ("first.disable", p),
            ("first.disable", c),
            ("second.disable", p),
            ("second.disable", c),
            ("toggler.late", t),
            ("first.late", o),
            ("toggler.update", t),
            ("toggler.late", t),
            ("first.late", o),
        ],
        "the flush that applies the toggle fires the subtree's OnDisable, script \
         types in execution order then nodes by entity index, before LateUpdate"
    );
    assert_eq!(head, 0, "nothing is left for the next pass head");
}

#[test]
fn set_enabled_true_in_update_fires_on_enable_across_the_subtree_by_execution_order_then_entity_index_before_late_update(
) {
    let mut scene = activity_scene();
    let (t, p, c, o) = (scene.t, scene.p, scene.c, scene.o);
    activity_frame(&mut scene, (p, false));
    take_activity_log();

    let head = activity_frame(&mut scene, (p, true));
    assert_eq!(
        take_activity_log(),
        vec![
            ("toggler.update", t),
            ("first.enable", p),
            ("first.enable", c),
            ("second.enable", p),
            ("second.enable", c),
            ("toggler.late", t),
            ("first.late", p),
            ("first.late", c),
            ("first.late", o),
            ("second.late", p),
            ("second.late", c),
            ("toggler.update", t),
            ("toggler.late", t),
            ("first.late", p),
            ("first.late", c),
            ("first.late", o),
            ("second.late", p),
            ("second.late", c),
        ],
        "the flush that applies the toggle fires the subtree's OnEnable, script \
         types in execution order then nodes by entity index, before LateUpdate"
    );
    assert_eq!(head, 0, "nothing is left for the next pass head");
}
