/// Full-lifecycle declared script logging every callback into its own state.
#[derive(Default, Clone)]
struct DeclTicks {
    starts: u32,
    trace: Vec<u8>,
}
impl Start for DeclTicks {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.starts += 1;
        self.trace.push(EV_START);
    }
}
impl Update for DeclTicks {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_UPDATE);
    }
}
impl FixedUpdate for DeclTicks {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_FIXED);
    }
}
impl LateUpdate for DeclTicks {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_LATE);
    }
}

#[test]
fn start_once_stage_order_and_enabled_gating_hold_for_declared_nodes() {
    let records = [record_decl!(DeclTicks, "pt::DeclTicks", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let cid = cid_of(&registry, "pt::DeclTicks");

    let a = spawn_scripted(&mut world, "pt::DeclTicks");
    let gated = spawn_scripted(&mut world, "pt::DeclTicks");
    attach_all(&mut world, &registry, 2);
    world.set_active(gated, false);

    let mut schedule = Schedule::new();
    // All four callbacks -> one node per stage.
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 3);

    // Frame 1: Fixed phase sees `a` unstarted (skip); Update fuses Start->Update;
    // Late fires the same frame. The gated entity is skipped everywhere and is
    // *not* marked started.
    schedule.run_once(&mut world);
    // SAFETY: both entities carry DeclTicks' column `cid`.
    assert_eq!(
        { script::<DeclTicks>(&world, a, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE],
        "first FixedUpdate defers to the next frame; first LateUpdate is same-frame"
    );
    assert!({ script::<DeclTicks>(&world, gated, cid) }
        .trace
        .is_empty());

    // Frame 2: `a` now ticks FixedUpdate too, and never re-Starts. A mid-run
    // attach starts on this cycle, not retroactively.
    let late_join = spawn_scripted(&mut world, "pt::DeclTicks");
    attach_all(&mut world, &registry, 1);
    schedule.run_once(&mut world);
    let a_state = { script::<DeclTicks>(&world, a, cid) };
    assert_eq!(
        a_state.trace,
        vec![EV_START, EV_UPDATE, EV_LATE, EV_FIXED, EV_UPDATE, EV_LATE]
    );
    assert_eq!(a_state.starts, 1, "Start fires exactly once");
    drop(a_state);
    assert_eq!(
        { script::<DeclTicks>(&world, late_join, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE]
    );

    // Re-enable the gated entity: it starts fresh on the next frame.
    world.set_active(gated, true);
    schedule.run_once(&mut world);
    let gated_state = { script::<DeclTicks>(&world, gated, cid) };
    assert_eq!(gated_state.trace, vec![EV_START, EV_UPDATE, EV_LATE]);
    assert_eq!(gated_state.starts, 1);
}

// ---- Mask gating: a tick-only declared type ----------------------------------

#[derive(Default, Clone)]
struct TickOnly {
    fixed: u32,
}
impl FixedUpdate for TickOnly {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.fixed += 1;
    }
}

#[test]
fn tick_only_declared_type_gets_bookkeeping_then_ticks() {
    let records = [record_decl!(TickOnly, "pt::TickOnly", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let e = spawn_scripted(&mut world, "pt::TickOnly");
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    // Update-stage bookkeeping node (no Start/Update thunks) + the fixed node.
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 2);

    schedule.run_once(&mut world); // frame 1: unstarted at Fixed, marked at Update
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // SAFETY: `e` carries TickOnly's column.
    assert_eq!(
        { script::<TickOnly>(&world, e, cid_of(&registry, "pt::TickOnly")) }.fixed,
        2,
        "first FixedUpdate lands the frame after the started checkpoint"
    );
}

// ---- The per-script enabled flag and its transitions ------------------------

const EV_ENABLE: u8 = b'E';
const EV_DISABLE: u8 = b'D';

/// Declared script logging the enable/disable transitions alongside its ticks.
#[derive(Default, Clone)]
struct DeclGated {
    starts: u32,
    trace: Vec<u8>,
}
impl OnEnable for DeclGated {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_ENABLE);
    }
}
impl OnDisable for DeclGated {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_DISABLE);
    }
}
impl Start for DeclGated {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.starts += 1;
        self.trace.push(EV_START);
    }
}
impl Update for DeclGated {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_UPDATE);
    }
}

#[test]
fn declared_transitions_fire_for_the_flag_and_for_the_hierarchy_gate() {
    let records = [record_decl!(DeclGated, "pt::DeclGated", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let cid = cid_of(&registry, "pt::DeclGated");

    // Authored disabled: attach fires no OnEnable, so nothing is owed at the head.
    let e = world.spawn();
    stage(&mut world, e, &[("pt::DeclGated", b"", false)]);
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    // Start/Update/OnEnable/OnDisable all ride the update node; no tick stages.
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);

    schedule.run_once(&mut world);
    schedule.run_once(&mut world);
    // SAFETY: `e` carries DeclGated's column `cid` (all reads below too).
    assert!(
        { script::<DeclGated>(&world, e, cid) }.trace.is_empty(),
        "a disabled instance neither transitions nor starts"
    );

    world.set_instance_enabled_by_id(e, cid, 0, true);
    schedule.run_once(&mut world);
    assert_eq!(
        { script::<DeclGated>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE],
        "OnEnable leads the pass that also pays the owed Start"
    );

    // The hierarchy gate feeds the same transition point.
    world.set_active(e, false);
    schedule.run_once(&mut world);
    assert_eq!(
        { script::<DeclGated>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    world.set_active(e, true);
    schedule.run_once(&mut world);
    let state = { script::<DeclGated>(&world, e, cid) };
    assert_eq!(
        state.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE, EV_ENABLE, EV_UPDATE]
    );
    assert_eq!(state.starts, 1, "Start is not re-paid after a transition");
}

// ---- A declared script toggling itself: landed at the flush barrier ----------

#[derive(Default, Clone)]
struct DeclToggle {
    updates: u32,
    trace: Vec<u8>,
    reads: Vec<bool>,
}
impl OnEnable for DeclToggle {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_ENABLE);
    }
}
impl OnDisable for DeclToggle {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_DISABLE);
    }
}
impl Start for DeclToggle {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_START);
    }
}
impl Update for DeclToggle {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.updates += 1;
        self.trace.push(EV_UPDATE);
        if self.updates == 1 {
            self.reads.push(cx.is_script_enabled());
            cx.set_script_enabled(true);
            self.reads.push(cx.is_script_enabled());
            cx.set_script_enabled(false);
            self.reads.push(cx.is_script_enabled());
        }
    }
}
impl LateUpdate for DeclToggle {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_LATE);
    }
}

#[test]
#[expect(clippy::disallowed_methods, reason = "the test checks script enable state the lifecycle owns")]
fn a_declared_scripts_own_toggle_fires_on_disable_at_the_flush_barrier() {
    let records = [record_decl!(DeclToggle, "pt::DeclToggle", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let cid = cid_of(&registry, "pt::DeclToggle");

    let e = spawn_scripted(&mut world, "pt::DeclToggle");
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 2);

    // Frame 1: Start then the self-disabling Update. The toggle is invisible until
    // the update phase's barrier lands it and fires OnDisable there - by the Late
    // phase it is in force.
    schedule.run_once(&mut world);
    assert!(
        !world.is_instance_enabled_by_id(e, cid, 0),
        "the buffered toggle was applied at the barrier, not dropped"
    );
    // SAFETY: `e` carries DeclToggle's column `cid` (all reads below too).
    assert_eq!(
        { script::<DeclToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE],
        "OnDisable fired at the barrier and the same frame's LateUpdate saw the toggle"
    );
    assert_eq!(
        { script::<DeclToggle>(&world, e, cid) }.reads,
        vec![true, true, false],
        "the buffered toggle already reads back inside the callback"
    );

    // Frame 2: nothing is owed and nothing runs.
    schedule.run_once(&mut world);
    assert_eq!(
        { script::<DeclToggle>(&world, e, cid) }.trace,
        vec![EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE]
    );

    // Re-enabled from outside: OnEnable and the ticks resume, Start does not.
    world.set_instance_enabled_by_id(e, cid, 0, true);
    schedule.run_once(&mut world);
    let state = { script::<DeclToggle>(&world, e, cid) };
    assert_eq!(
        state.trace,
        vec![
            EV_ENABLE, EV_START, EV_UPDATE, EV_DISABLE, EV_ENABLE, EV_UPDATE, EV_LATE
        ]
    );
    assert_eq!(state.updates, 2);
}

#[derive(Default, Clone)]
struct DeclFocusLostOnly {
    lost: u32,
}

impl crate::callbacks::OnApplicationFocusLost for DeclFocusLostOnly {
    fn on_application_focus_lost(&mut self, _cx: &mut ScriptCtx) {
        self.lost += 1;
    }
}

#[test]
fn focus_lost_only_declared_script_installs_an_update_node_and_receives_signal() {
    let records = [record_decl!(DeclFocusLostOnly, "pt::DeclFocusLostOnly", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let cid = cid_of(&registry, "pt::DeclFocusLostOnly");

    let e = spawn_scripted(&mut world, "pt::DeclFocusLostOnly");
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);
    schedule.run_once(&mut world);

    let report = crate::application::run_native_application_signal(
        &mut world,
        &registry,
        crate::mask::Callback::OnApplicationFocusLost,
    );
    assert_eq!(report.invoked, 1);
    // SAFETY: `cid` is DeclFocusLostOnly's column and `e` carries it.
    assert_eq!({ script::<DeclFocusLostOnly>(&world, e, cid) }.lost, 1);
}
