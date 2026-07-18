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
        unsafe { script::<DeclTicks>(&world, a, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE],
        "first FixedUpdate defers to the next frame; first LateUpdate is same-frame"
    );
    assert!(unsafe { script::<DeclTicks>(&world, gated, cid) }
        .trace
        .is_empty());

    // Frame 2: `a` now ticks FixedUpdate too, and never re-Starts. A mid-run
    // attach starts on this cycle, not retroactively.
    let late_join = spawn_scripted(&mut world, "pt::DeclTicks");
    attach_all(&mut world, &registry, 1);
    schedule.run_once(&mut world);
    let a_state = unsafe { script::<DeclTicks>(&world, a, cid) };
    assert_eq!(
        a_state.trace,
        vec![EV_START, EV_UPDATE, EV_LATE, EV_FIXED, EV_UPDATE, EV_LATE]
    );
    assert_eq!(a_state.starts, 1, "Start fires exactly once");
    assert_eq!(
        unsafe { script::<DeclTicks>(&world, late_join, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE]
    );

    // Re-enable the gated entity: it starts fresh on the next frame.
    world.set_active(gated, true);
    schedule.run_once(&mut world);
    let gated_state = unsafe { script::<DeclTicks>(&world, gated, cid) };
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
        unsafe { script::<TickOnly>(&world, e, cid_of(&registry, "pt::TickOnly")) }.fixed,
        2,
        "first FixedUpdate lands the frame after the started checkpoint"
    );
}
