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
unsafe fn gated_trace(world: &World, entity: Entity, cid: acacia_ecs::ComponentTypeId) -> Vec<u8> {
    // SAFETY: forwarded from this function's contract.
    unsafe { script::<Gated>(world, entity, cid) }.trace.clone()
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
    assert_eq!(unsafe { gated_trace(&world, e, cid) }, vec![EV_AWAKE]);

    // Two passes change nothing: no transition is owed (it never went enable-side)
    // and a non-effective instance neither starts nor updates.
    let r1 = run_native_update(&mut world, &registry);
    assert_eq!((r1.transitioned, r1.started, r1.invoked), (0, 0, 0));
    run_native_update(&mut world, &registry);
    assert_eq!(unsafe { gated_trace(&world, e, cid) }, vec![EV_AWAKE]);
    assert!(
        !is_started(&world, &registry, "test_game::Gated", e),
        "a disabled instance is never marked started"
    );

    set_script_enabled(&mut world, &registry, "test_game::Gated", e, true);

    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (1, 1, 1));
    assert_eq!(
        unsafe { gated_trace(&world, e, cid) },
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
        unsafe { gated_trace(&world, e, cid) },
        vec![EV_AWAKE, EV_ENABLE, EV_START, EV_UPDATE]
    );

    world.set_active(e, false);
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (1, 0, 0));
    assert_eq!(
        unsafe { gated_trace(&world, e, cid) },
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
        unsafe { gated_trace(&world, e, cid) },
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
    // immediately, so the same frame's LateUpdate is already gated out.
    run_native_update(&mut world, &registry);
    assert_eq!(
        run_native_late_update(&mut world, &registry).invoked,
        0,
        "the tick runner honours the just-written flag"
    );
    // SAFETY: `cid` is SelfToggle's column and `e` carries it (all reads below).
    assert_eq!(
        unsafe { script::<SelfToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE]
    );

    // Frame 2: the toggle's OnDisable lands at the head of the pass; nothing else
    // runs for it.
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.transitioned, r2.started, r2.invoked), (1, 0, 0));
    assert_eq!(
        unsafe { script::<SelfToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    // Re-enabled from outside: OnEnable and Update resume, Start does not re-fire.
    set_script_enabled(&mut world, &registry, "test_game::SelfToggle", e, true);
    let r3 = run_native_update(&mut world, &registry);
    assert_eq!((r3.transitioned, r3.started, r3.invoked), (1, 0, 1));
    let state = unsafe { script::<SelfToggle>(&world, e, cid) };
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
    let state = unsafe { script::<StartDisabler>(&world, e, cid) };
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
