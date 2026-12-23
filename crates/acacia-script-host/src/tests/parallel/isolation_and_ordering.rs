#[derive(Default, Clone)]
struct DeclLog;
impl Update for DeclLog {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        MIX_LOG.lock().unwrap().push("declared");
    }
}
#[derive(Default, Clone)]
struct ExclLog;
impl Update for ExclLog {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        MIX_LOG.lock().unwrap().push("exclusive");
    }
}

#[test]
fn declared_and_exclusive_scripts_mix_deterministically() {
    MIX_LOG.lock().unwrap().clear();
    let records = [
        record_decl!(DeclLog, "pt::DeclLog", RP, E, E, E),
        // No declarations: stays exclusive, driven by the stage runner.
        record_decl!(ExclLog, "pt::ExclLog", E, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    spawn_scripted(&mut world, "pt::DeclLog");
    spawn_scripted(&mut world, "pt::ExclLog");
    attach_all(&mut world, &registry, 2);

    // Production wiring shape: declared parallel nodes + the world-exclusive
    // update runner (which skips declared types) in the same phase.
    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);
    let handle = Arc::new(registry);
    let runner = handle.clone();
    schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_UPDATE_PHASE,
        native_script_update_key(),
        NATIVE_SCRIPTS_UPDATE_SET,
        move |world| {
            run_native_update(world, &runner);
        },
    );

    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // Per frame: the declared node first (Declared sorts before WorldExclusive
    // and the exclusive runner is a full barrier), then the exclusive runner -
    // and each script ran exactly once per frame (no double-run of the declared
    // type by the exclusive runner).
    assert_eq!(
        *MIX_LOG.lock().unwrap(),
        vec!["declared", "exclusive", "declared", "exclusive"]
    );
}

// ---- Undeclared access: crude, caught, sound ---------------------------------

static VIOLATION_PRE: AtomicU32 = AtomicU32::new(0);
static VIOLATION_POST: AtomicU32 = AtomicU32::new(0);

/// Declares only read(Position) but tries to *write* Velocity: the declared cx
/// must panic (crude), the runner must catch it (sound), and the rest of the
/// pass must proceed.
#[derive(Default, Clone)]
struct Violator;
impl Update for Violator {
    fn update(&mut self, cx: &mut ScriptCtx) {
        VIOLATION_PRE.fetch_add(1, Ordering::SeqCst);
        let own = cx.entity();
        let _ = cx.get_on_mut::<Velocity>(own); // undeclared write -> panics
        VIOLATION_POST.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default, Clone)]
struct Bystander {
    updates: u32,
}
impl Update for Bystander {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}

#[test]
fn undeclared_access_panics_crudely_and_is_isolated() {
    let records = [
        record_decl!(Violator, "pt::Violator", RP, E, E, E),
        record_decl!(Bystander, "pt::Bystander", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    let bad = spawn_scripted(&mut world, "pt::Violator");
    let good = spawn_scripted(&mut world, "pt::Bystander");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // The violation fired every frame, never completed, and poisoned nothing.
    assert_eq!(VIOLATION_PRE.load(Ordering::SeqCst), 2);
    assert_eq!(VIOLATION_POST.load(Ordering::SeqCst), 0);
    assert!(world.is_alive(bad), "violator entity untouched");
    // SAFETY: `good` carries Bystander's column.
    assert_eq!(
        { script::<Bystander>(&world, good, cid_of(&registry, "pt::Bystander")) }.updates,
        2,
        "the sibling declared script kept running"
    );
}

// ---- A plain script panic on a worker is isolated ----------------------------

#[derive(Default, Clone)]
struct WorkerPanicker;
impl Update for WorkerPanicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        panic!("boom from a declared script on a worker");
    }
}

#[test]
fn a_panicking_declared_script_does_not_poison_the_frame() {
    let records = [
        record_decl!(WorkerPanicker, "pt::WorkerPanicker", RP, E, E, E),
        record_decl!(Bystander, "pt::Bystander2", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    let bad = spawn_scripted(&mut world, "pt::WorkerPanicker");
    let good = spawn_scripted(&mut world, "pt::Bystander2");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    // Both frames complete: the per-callback catch on the worker eats the panic
    // before it can reach the executor's node-level unwind path.
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    assert!(world.is_alive(bad));
    // SAFETY: `good` carries Bystander's column.
    assert_eq!(
        { script::<Bystander>(&world, good, cid_of(&registry, "pt::Bystander2")) }.updates,
        2
    );
}

// ---- Deferred commands from concurrent nodes apply deterministically --------

static DEF_VICTIM: Mutex<Option<Entity>> = Mutex::new(None);
static DEF_TARGET_A: Mutex<Option<Entity>> = Mutex::new(None);
static DEF_TARGET_B: Mutex<Option<Entity>> = Mutex::new(None);

#[derive(Default, Clone)]
struct DeferA;
impl Update for DeferA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = DEF_VICTIM.lock().unwrap().expect("victim set");
        let parent = DEF_TARGET_A.lock().unwrap().expect("target set");
        cx.reparent(victim, Some(parent), ReparentMode::KeepLocalPose);
    }
}
#[derive(Default, Clone)]
struct DeferB;
impl Update for DeferB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = DEF_VICTIM.lock().unwrap().expect("victim set");
        let parent = DEF_TARGET_B.lock().unwrap().expect("target set");
        cx.reparent(victim, Some(parent), ReparentMode::KeepLocalPose);
    }
}

#[test]
fn deferred_commands_from_concurrent_scripts_apply_in_type_id_order() {
    let records = [
        record_decl!(DeferA, "pt::DeferA", RP, E, E, E),
        record_decl!(DeferB, "pt::DeferB", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    spawn_scripted(&mut world, "pt::DeferA");
    spawn_scripted(&mut world, "pt::DeferB");
    let victim = world.spawn();
    let pa = world.spawn();
    let pb = world.spawn();
    *DEF_VICTIM.lock().unwrap() = Some(victim);
    *DEF_TARGET_A.lock().unwrap() = Some(pa);
    *DEF_TARGET_B.lock().unwrap() = Some(pb);
    attach_all(&mut world, &registry, 2);

    // The documented rule: flush order is ascending script-type-id, so both
    // SetParent commands land every frame and the higher-id type's wins.
    let id_a = registry
        .get(ScriptTypeId::from_name("pt::DeferA"))
        .unwrap()
        .type_id()
        .value();
    let id_b = registry
        .get(ScriptTypeId::from_name("pt::DeferB"))
        .unwrap()
        .type_id()
        .value();
    let expected = if id_a > id_b { pa } else { pb };

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    for _ in 0..3 {
        schedule.run_once(&mut world);
        assert_eq!(
            world.get_component::<Parent>(victim).map(|p| p.0),
            Some(expected),
            "flush order (ascending type id) must be deterministic every frame"
        );
    }

    *DEF_VICTIM.lock().unwrap() = None;
    *DEF_TARGET_A.lock().unwrap() = None;
    *DEF_TARGET_B.lock().unwrap() = None;
}

// ---- execution_order re-orders the command flush -----------------------------

static ORD_VICTIM: Mutex<Option<Entity>> = Mutex::new(None);
static ORD_TARGET_A: Mutex<Option<Entity>> = Mutex::new(None);
static ORD_TARGET_B: Mutex<Option<Entity>> = Mutex::new(None);

#[derive(Default, Clone)]
struct OrderedDeferA;
impl Update for OrderedDeferA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = ORD_VICTIM.lock().unwrap().expect("victim set");
        let parent = ORD_TARGET_A.lock().unwrap().expect("target set");
        cx.reparent(victim, Some(parent), ReparentMode::KeepLocalPose);
    }
}
#[derive(Default, Clone)]
struct OrderedDeferB;
impl Update for OrderedDeferB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = ORD_VICTIM.lock().unwrap().expect("victim set");
        let parent = ORD_TARGET_B.lock().unwrap().expect("target set");
        cx.reparent(victim, Some(parent), ReparentMode::KeepLocalPose);
    }
}

#[test]
fn execution_order_re_orders_the_command_flush() {
    // Give the *larger*-id type the lower execution_order: it registers and so
    // flushes first, meaning the smaller-id type's command lands last and wins
    // - the opposite winner the bare type-id tiebreak would pick.
    let id_a = ScriptTypeId::from_name("pt::OrderedDeferA").value();
    let id_b = ScriptTypeId::from_name("pt::OrderedDeferB").value();
    let (order_a, order_b) = if id_a > id_b { (-1, 0) } else { (0, -1) };
    let records = [
        ScriptRecord {
            execution_order: order_a,
            ..record_decl!(OrderedDeferA, "pt::OrderedDeferA", RP, E, E, E)
        },
        ScriptRecord {
            execution_order: order_b,
            ..record_decl!(OrderedDeferB, "pt::OrderedDeferB", RP, E, E, E)
        },
    ];
    let (registry, mut world) = setup(&records);
    spawn_scripted(&mut world, "pt::OrderedDeferA");
    spawn_scripted(&mut world, "pt::OrderedDeferB");
    let victim = world.spawn();
    let pa = world.spawn();
    let pb = world.spawn();
    *ORD_VICTIM.lock().unwrap() = Some(victim);
    *ORD_TARGET_A.lock().unwrap() = Some(pa);
    *ORD_TARGET_B.lock().unwrap() = Some(pb);
    attach_all(&mut world, &registry, 2);

    let expected = if id_a > id_b { pb } else { pa };

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    for _ in 0..3 {
        schedule.run_once(&mut world);
        assert_eq!(
            world.get_component::<Parent>(victim).map(|p| p.0),
            Some(expected),
            "flush order must follow (execution_order, type id) every frame"
        );
    }

    *ORD_VICTIM.lock().unwrap() = None;
    *ORD_TARGET_A.lock().unwrap() = None;
    *ORD_TARGET_B.lock().unwrap() = None;
}

// ---- Start-once, stage ordering, enabled gating -------------------------------

const EV_START: u8 = b'S';
const EV_UPDATE: u8 = b'U';
const EV_FIXED: u8 = b'F';
const EV_LATE: u8 = b'L';
