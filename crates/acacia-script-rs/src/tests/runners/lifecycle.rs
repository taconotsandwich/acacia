// ---- Fixtures: the per-script enabled flag and its transitions --------------

const EV_AWAKE: u8 = 2;
const EV_ENABLE: u8 = 3;
const EV_DISABLE: u8 = 4;
const EV_DESTROY: u8 = 5;

/// Logs the whole attach-plus-tick lifecycle into its own state, so a test can
/// read the exact callback order back off the live instance.
#[derive(Default, Clone)]
struct Gated {
    trace: Vec<u8>,
}
nofields!(Gated);

impl Awake for Gated {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_AWAKE);
    }
}
impl OnEnable for Gated {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_ENABLE);
    }
}
impl OnDisable for Gated {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_DISABLE);
    }
}
impl Start for Gated {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_START);
    }
}
impl Update for Gated {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_UPDATE);
    }
}

/// Read `entity`'s `Gated` trace.
///
/// # Safety
///
/// `cid` must be `Gated`'s column and `entity` must carry it.
fn gated_trace(world: &World, entity: Entity, cid: acacia_ecs::ComponentTypeId) -> Vec<u8> {
    // SAFETY: forwarded from this function's contract.
    { script::<Gated>(world, entity, cid) }.trace.clone()
}

#[test]
fn authored_disabled_instance_stays_dark_until_the_flag_flips() {
    let records = [record!(Gated, "test_game::Gated")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::Gated");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Gated", b"", false)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    // Attach fires Awake but not OnEnable: the authored flag gates it.
    // SAFETY: `cid` is Gated's column and `e` carries it (all reads below too).
    assert_eq!({ gated_trace(&world, e, cid) }, vec![EV_AWAKE]);

    // Two passes change nothing: no transition is owed (it never went enable-side)
    // and a non-effective instance neither starts nor updates.
    let r1 = run_native_update(&mut world, &registry);
    assert_eq!((r1.transitioned, r1.started, r1.invoked), (0, 0, 0));
    run_native_update(&mut world, &registry);
    assert_eq!({ gated_trace(&world, e, cid) }, vec![EV_AWAKE]);
    assert!(
        !is_started(&world, &registry, "test_game::Gated", e),
        "a disabled instance is never marked started"
    );

    set_script_enabled(&mut world, &registry, "test_game::Gated", e, true);

    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (1, 1, 1));
    assert_eq!(
        { gated_trace(&world, e, cid) },
        vec![EV_AWAKE, EV_ENABLE, EV_START, EV_UPDATE],
        "OnEnable leads, then the owed Start, then Update - all in one pass"
    );
}

#[test]
fn hierarchy_deactivation_fires_a_disable_transition_and_reactivation_an_enable() {
    let records = [record!(Gated, "test_game::Gated")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::Gated");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Gated", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    let r1 = run_native_update(&mut world, &registry);
    assert_eq!(r1.transitioned, 0, "attach already left it enable-side");
    // SAFETY: `cid` is Gated's column and `e` carries it (all reads below too).
    assert_eq!(
        { gated_trace(&world, e, cid) },
        vec![EV_AWAKE, EV_ENABLE, EV_START, EV_UPDATE]
    );

    world.set_active(e, false);
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (1, 0, 0));
    assert_eq!(
        { gated_trace(&world, e, cid) },
        vec![EV_AWAKE, EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    world.set_active(e, true);
    let r3 = run_native_update(&mut world, &registry);
    assert_eq!(
        (r3.transitioned, r3.started, r3.invoked),
        (1, 0, 1),
        "OnEnable fires again; Start does not"
    );
    assert_eq!(
        { gated_trace(&world, e, cid) },
        vec![EV_AWAKE, EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE, EV_ENABLE, EV_UPDATE]
    );
}

// ---- Fixture: a script that disables itself from its own Update -------------

#[derive(Default, Clone)]
struct SelfToggle {
    updates: u32,
    trace: Vec<u8>,
}
nofields!(SelfToggle);

impl OnEnable for SelfToggle {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_ENABLE);
    }
}
impl OnDisable for SelfToggle {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_DISABLE);
    }
}
impl Start for SelfToggle {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_START);
    }
}
impl Update for SelfToggle {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.updates += 1;
        self.trace.push(EV_UPDATE);
        if self.updates == 1 {
            cx.set_script_enabled(false);
        }
    }
}
impl LateUpdate for SelfToggle {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_LATE);
    }
}

const EV_LATE: u8 = 6;

#[test]
fn a_self_disabling_script_stops_ticking_and_resumes_without_re_starting() {
    let records = [record!(SelfToggle, "test_game::SelfToggle")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::SelfToggle");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::SelfToggle", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    // Frame 1: Start, then the Update that disables the instance. The flag lands
    // when that Update returns and fires OnDisable there, so the same frame's
    // LateUpdate is already gated out.
    run_native_update(&mut world, &registry);
    assert_eq!(
        run_native_late_update(&mut world, &registry).invoked,
        0,
        "the tick runner honours the just-written flag"
    );
    // SAFETY: `cid` is SelfToggle's column and `e` carries it (all reads below).
    assert_eq!(
        { script::<SelfToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    // Frame 2: nothing is owed and nothing runs for it.
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (0, 0, 0));
    assert_eq!(
        { script::<SelfToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    // Re-enabled from outside: OnEnable and Update resume, Start does not re-fire.
    set_script_enabled(&mut world, &registry, "test_game::SelfToggle", e, true);
    let r3 = run_native_update(&mut world, &registry);
    assert_eq!((r3.transitioned, r3.started, r3.invoked), (1, 0, 1));
    let state = { script::<SelfToggle>(&world, e, cid) };
    assert_eq!(
        state.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE, EV_ENABLE, EV_UPDATE]
    );
    assert_eq!(state.updates, 2);
}

// ---- Fixture: a script that disables itself from its own Start --------------

#[derive(Default, Clone)]
struct StartDisabler {
    starts: u32,
    updates: u32,
}
nofields!(StartDisabler);

impl Start for StartDisabler {
    fn start(&mut self, cx: &mut ScriptCtx) {
        self.starts += 1;
        cx.set_script_enabled(false);
    }
}
impl Update for StartDisabler {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}

#[test]
fn disabling_from_start_skips_the_same_pass_update_and_never_re_starts() {
    let records = [record!(StartDisabler, "test_game::StartDisabler")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::StartDisabler");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::StartDisabler", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    let r1 = run_native_update(&mut world, &registry);
    assert_eq!(
        (r1.started, r1.invoked),
        (1, 0),
        "Start ran; the same pass's Update saw the fresh flag and skipped"
    );
    assert!(
        is_started(&world, &registry, "test_game::StartDisabler", e),
        "a Start that ran is marked started even though it disabled itself"
    );

    set_script_enabled(&mut world, &registry, "test_game::StartDisabler", e, true);
    run_native_update(&mut world, &registry);
    // SAFETY: `cid` is StartDisabler's column and `e` carries it.
    let state = { script::<StartDisabler>(&world, e, cid) };
    assert_eq!(state.starts, 1, "Start never re-fires");
    assert_eq!(state.updates, 1);
}

// ---- Fixture: teardown pairs against the transition-advanced bit ------------

static PAIRING_LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct Pairing;
nofields!(Pairing);

impl OnEnable for Pairing {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        PAIRING_LOG.lock().unwrap().push(EV_ENABLE);
    }
}
impl OnDisable for Pairing {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        PAIRING_LOG.lock().unwrap().push(EV_DISABLE);
    }
}
impl OnDestroy for Pairing {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        PAIRING_LOG.lock().unwrap().push(EV_DESTROY);
    }
}
impl Update for Pairing {
    fn update(&mut self, _cx: &mut ScriptCtx) {}
}

#[test]
fn teardown_does_not_re_disable_an_instance_the_transition_already_disabled() {
    PAIRING_LOG.lock().unwrap().clear();

    let records = [record!(Pairing, "test_game::Pairing")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Pairing", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    // Disable through the flag, then let the pass fire the paired OnDisable.
    set_script_enabled(&mut world, &registry, "test_game::Pairing", e, false);
    assert_eq!(run_native_update(&mut world, &registry).transitioned, 1);

    assert!(world.despawn(e));
    assert_eq!(
        *PAIRING_LOG.lock().unwrap(),
        vec![EV_ENABLE, EV_DISABLE, EV_DESTROY],
        "teardown adds only OnDestroy: the OnDisable was already paired off"
    );
}

// ---- Fixtures: a toggle fires its transition where it lands -----------------

std::thread_local! {
    /// The cross-script callback order the landing tests read back. The
    /// exclusive runners dispatch on the calling thread, so a per-thread log
    /// keeps concurrently running tests apart.
    static LANDING_LOG: core::cell::RefCell<Vec<&'static str>> =
        const { core::cell::RefCell::new(Vec::new()) };
}

fn log_landing(event: &'static str) {
    LANDING_LOG.with(|log| log.borrow_mut().push(event));
}

fn take_landing_log() -> Vec<&'static str> {
    LANDING_LOG.with(|log| log.take())
}

/// Disables the `LandingTarget` on its own node from every `Update`.
#[derive(Default, Clone)]
struct LandingDisabler;
nofields!(LandingDisabler);

impl Update for LandingDisabler {
    fn update(&mut self, cx: &mut ScriptCtx) {
        log_landing("disabler.update");
        let node = cx.entity();
        assert!(cx.set_component_enabled::<LandingTarget>(node, false));
    }
}

#[derive(Default, Clone)]
struct LandingTarget;
nofields!(LandingTarget);

impl acacia_ecs::Component for LandingTarget {
    const ENABLEABLE: bool = true;

    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "test_game::LandingTarget"
    }
}
impl acacia_ecs::EnableableComponent for LandingTarget {}
impl OnDisable for LandingTarget {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        log_landing("target.disable");
    }
}
impl Update for LandingTarget {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        log_landing("target.update");
    }
}

/// Disables itself from its `Update`.
#[derive(Default, Clone)]
struct LandingSelf;
nofields!(LandingSelf);

impl OnDisable for LandingSelf {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        log_landing("self.disable");
    }
}
impl Update for LandingSelf {
    fn update(&mut self, cx: &mut ScriptCtx) {
        log_landing("self.update");
        cx.set_script_enabled(false);
    }
}

/// Runs after the other landing fixtures and logs its `Update`.
#[derive(Default, Clone)]
struct LandingWitness;
nofields!(LandingWitness);

impl Update for LandingWitness {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        log_landing("witness.update");
    }
}

#[test]
fn a_script_disabled_by_an_earlier_script_runs_on_disable_before_the_next_script_callback() {
    take_landing_log();
    let mut records = [
        record!(LandingDisabler, "test_game::LandingDisabler"),
        record!(LandingTarget, "test_game::LandingTarget"),
        record!(LandingWitness, "test_game::LandingWitness"),
    ];
    records[0].execution_order = -1;
    records[2].execution_order = 1;
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    let e = world.spawn();
    stage(
        &mut world,
        e,
        &[
            ("test_game::LandingDisabler", b"", true),
            ("test_game::LandingTarget", b"", true),
            ("test_game::LandingWitness", b"", true),
        ],
    );
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        3
    );

    let r1 = run_native_update(&mut world, &registry);
    assert_eq!(
        take_landing_log(),
        vec!["disabler.update", "target.disable", "witness.update"],
        "the target's OnDisable runs when the disabler's Update returns"
    );
    assert_eq!(r1.transitioned, 0, "nothing is left for the pass head");

    let r2 = run_native_update(&mut world, &registry);
    assert_eq!(r2.transitioned, 0);
    assert_eq!(
        take_landing_log(),
        vec!["disabler.update", "witness.update"],
        "re-disabling a disabled script fires nothing"
    );
}

#[test]
fn a_self_disabling_script_runs_on_disable_when_its_update_returns() {
    take_landing_log();
    let mut records = [
        record!(LandingSelf, "test_game::LandingSelf"),
        record!(LandingWitness, "test_game::LandingWitness"),
    ];
    records[1].execution_order = 1;
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    let e = world.spawn();
    stage(
        &mut world,
        e,
        &[
            ("test_game::LandingSelf", b"", true),
            ("test_game::LandingWitness", b"", true),
        ],
    );
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        2
    );

    let r1 = run_native_update(&mut world, &registry);
    assert_eq!(
        take_landing_log(),
        vec!["self.update", "self.disable", "witness.update"],
        "the self-toggle fires before the next script runs"
    );
    assert_eq!(r1.transitioned, 0, "nothing is left for the pass head");

    run_native_update(&mut world, &registry);
    assert_eq!(take_landing_log(), vec!["witness.update"]);
}

/// Reads its own enabled state around each of its own toggles.
#[derive(Default, Clone)]
struct ReadBack {
    reads: Vec<bool>,
}
nofields!(ReadBack);

impl Update for ReadBack {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.reads.push(cx.is_script_enabled());
        cx.set_script_enabled(false);
        self.reads.push(cx.is_script_enabled());
        cx.set_script_enabled(true);
        self.reads.push(cx.is_script_enabled());
        cx.set_script_enabled(false);
    }
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks script enable state the lifecycle owns"
)]
fn set_script_enabled_reads_back_the_new_value_inside_the_same_callback() {
    let records = [record!(ReadBack, "test_game::ReadBack")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::ReadBack");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::ReadBack", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    run_native_update(&mut world, &registry);
    // SAFETY: `cid` is ReadBack's column and `e` carries it.
    assert_eq!(
        { script::<ReadBack>(&world, e, cid) }.reads,
        vec![true, false, true]
    );
    assert!(
        !world.is_instance_enabled_by_id(e, cid, 0),
        "the last toggle is the one that lands"
    );
}

/// Disables the `LandingTarget` on its own node from its teardown `OnDisable`.
#[derive(Default, Clone)]
struct TeardownDisabler;
nofields!(TeardownDisabler);

impl OnDisable for TeardownDisabler {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        log_landing("disabler.disable");
        let node = cx.entity();
        assert!(cx.set_component_enabled::<LandingTarget>(node, false));
    }
}

#[test]
fn a_teardown_on_disable_that_disables_a_sibling_fires_the_siblings_on_disable_once() {
    take_landing_log();
    let records = [
        record!(TeardownDisabler, "test_game::TeardownDisabler"),
        record!(LandingTarget, "test_game::LandingTarget"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let e = world.spawn();
    stage(
        &mut world,
        e,
        &[
            ("test_game::TeardownDisabler", b"", true),
            ("test_game::LandingTarget", b"", true),
        ],
    );
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        2
    );

    assert!(world.despawn(e));
    let mut log = take_landing_log();
    log.sort_unstable();
    assert_eq!(
        log,
        vec!["disabler.disable", "target.disable"],
        "whichever runs first, each OnDisable fires exactly once"
    );
}
