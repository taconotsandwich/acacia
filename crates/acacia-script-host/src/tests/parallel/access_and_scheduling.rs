/// Reads its node's `Velocity` and `TimeResource` (declared reads) and
/// integrates into `Position` (declared write), all through the declared cx.
#[derive(Default, Clone)]
struct Mover;
impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        assert!(cx.has::<Velocity>(), "declared read: has() must see it");
        let vel = cx.get::<Velocity>().map(|v| v.v).unwrap_or(0.0);
        let dt = cx
            .resource::<TimeResource>()
            .map(|t| t.delta_time)
            .unwrap_or(0.0);
        assert_eq!(dt, cx.delta_time(), "ctx timing mirrors TimeResource");
        if let Some(pos) = cx.get_mut::<Position>() {
            pos.x += vel * dt;
        }
    }
}

#[test]
fn declared_script_reads_and_writes_components_through_cx() {
    let records = [record_decl!(Mover, "pt::Mover", RV, WP, RT, E)];
    let (registry, mut world) = setup(&records);

    let e = spawn_scripted(&mut world, "pt::Mover");
    world.add_component(e, Position { x: 0.0 });
    world.add_component(e, Velocity { v: 2.0 });
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);

    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // Two frames at v=2.0, dt=0.5 -> x advanced by 2.0 exactly.
    let pos = world.get_component::<Position>(e).expect("Position lives");
    assert_eq!(pos.x, 2.0, "declared read(Velocity)/write(Position) flowed");
}

// ---- Two disjoint declared types really overlap (rendezvous-proved) ---------

static RV_ARRIVED: AtomicU32 = AtomicU32::new(0);
static RV_COMPLETED: AtomicU32 = AtomicU32::new(0);
static RV_TIMED_OUT: AtomicBool = AtomicBool::new(false);
static RV_SERIALIZED: AtomicBool = AtomicBool::new(false);
static RV_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Two-party barrier: each participant announces itself, then waits to observe
/// the other *inside its own callback window*. Under serialization the first
/// party can never see the second and times out - so completing without a
/// timeout proves the two callbacks were live simultaneously (real overlap).
fn rendezvous() {
    if RV_COMPLETED.load(Ordering::SeqCst) != 0 {
        RV_SERIALIZED.store(true, Ordering::SeqCst);
    }
    RV_ARRIVED.fetch_add(1, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    while RV_ARRIVED.load(Ordering::SeqCst) < 2 {
        if Instant::now() > deadline {
            RV_TIMED_OUT.store(true, Ordering::SeqCst);
            break;
        }
        core::hint::spin_loop();
    }
    RV_COMPLETED.fetch_add(1, Ordering::SeqCst);
}

#[derive(Default, Clone)]
struct RvA {
    ran: bool,
}
impl Update for RvA {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        rendezvous();
        self.ran = true;
    }
}
#[derive(Default, Clone)]
struct RvB {
    ran: bool,
}
impl Update for RvB {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        rendezvous();
        self.ran = true;
    }
}

#[test]
fn disjoint_declared_types_serialize_in_a_single_worker_pool() {
    check_disjoint_execution(1, false);
}

#[test]
#[ignore = "requires the verifier's isolated sequential/parallel Cargo feature matrix"]
fn disjoint_declared_types_follow_the_selected_executor() {
    let parallel = match std::env::var("ACACIA_TEST_SCRIPT_EXECUTOR").as_deref() {
        Ok("sequential") => false,
        Ok("parallel") => true,
        _ => panic!("set ACACIA_TEST_SCRIPT_EXECUTOR to sequential or parallel for this matrix test"),
    };
    check_disjoint_execution(2, parallel);
}

fn check_disjoint_execution(workers: usize, parallel: bool) {
    let _guard = RV_TEST_LOCK.lock().unwrap();
    RV_ARRIVED.store(0, Ordering::SeqCst);
    RV_COMPLETED.store(0, Ordering::SeqCst);
    RV_TIMED_OUT.store(false, Ordering::SeqCst);
    RV_SERIALIZED.store(false, Ordering::SeqCst);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .expect("create controlled scheduler pool");
    pool.install(|| run_disjoint_execution(parallel));
}

fn run_disjoint_execution(parallel: bool) {
    let records = [
        record_decl!(RvA, "pt::RvA", RP, E, E, E),
        record_decl!(RvB, "pt::RvB", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);

    // The scheduler's own predicate agrees the two cannot conflict (read/read
    // plus distinct self columns) - the *classified* half of the claim.
    let a = registry.get(ScriptTypeId::from_name("pt::RvA")).unwrap();
    let b = registry.get(ScriptTypeId::from_name("pt::RvB")).unwrap();
    assert!(!a
        .resolved_access()
        .unwrap()
        .conflicts_with(b.resolved_access().unwrap()));

    let ea = spawn_scripted(&mut world, "pt::RvA");
    let eb = spawn_scripted(&mut world, "pt::RvB");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 2);
    schedule.run_once(&mut world);

    // SAFETY: each cid is the fixture's own column and its entity carries it.
    assert!({ script::<RvA>(&world, ea, cid_of(&registry, "pt::RvA")) }.ran);
    assert!({ script::<RvB>(&world, eb, cid_of(&registry, "pt::RvB")) }.ran);

    assert_eq!(RV_ARRIVED.load(Ordering::SeqCst), 2);
    assert_eq!(RV_COMPLETED.load(Ordering::SeqCst), 2);
    assert_eq!(
        RV_TIMED_OUT.load(Ordering::SeqCst),
        !parallel,
        "only sequential execution must time out waiting for the second callback"
    );
    assert_eq!(
        RV_SERIALIZED.load(Ordering::SeqCst),
        !parallel,
        "only sequential execution may finish one callback before starting the other"
    );
}

// ---- Two conflicting declared types serialize --------------------------------

static CRIT_IN: AtomicBool = AtomicBool::new(false);
static CRIT_OVERLAP: AtomicBool = AtomicBool::new(false);
static CRIT_TARGET: Mutex<Option<Entity>> = Mutex::new(None);

/// A deliberately racy read-modify-write on the shared `Health` target: if two
/// instances ever overlap, the overlap flag trips and/or an update is lost.
fn bump_shared_health(cx: &mut ScriptCtx) {
    if CRIT_IN.swap(true, Ordering::SeqCst) {
        CRIT_OVERLAP.store(true, Ordering::SeqCst);
    }
    let target = CRIT_TARGET.lock().unwrap().expect("target set");
    let hp = cx.get_on_mut::<Health>(target).expect("target has Health");
    let read = hp.value;
    busy_wait(Duration::from_millis(2));
    hp.value = read + 1;
    CRIT_IN.store(false, Ordering::SeqCst);
}

#[derive(Default, Clone)]
struct WrA;
impl Update for WrA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        bump_shared_health(cx);
    }
}
#[derive(Default, Clone)]
struct WrB;
impl Update for WrB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        bump_shared_health(cx);
    }
}

#[test]
fn conflicting_declared_types_serialize() {
    let records = [
        record_decl!(WrA, "pt::WrA", E, WH, E, E),
        record_decl!(WrB, "pt::WrB", E, WH, E, E),
    ];
    let (registry, mut world) = setup(&records);

    // The graph is built from exactly this predicate: write/write conflicts.
    let a = registry.get(ScriptTypeId::from_name("pt::WrA")).unwrap();
    let b = registry.get(ScriptTypeId::from_name("pt::WrB")).unwrap();
    assert!(a
        .resolved_access()
        .unwrap()
        .conflicts_with(b.resolved_access().unwrap()));

    spawn_scripted(&mut world, "pt::WrA");
    spawn_scripted(&mut world, "pt::WrB");
    let target = world.spawn();
    world.add_component(target, Health { value: 0 });
    *CRIT_TARGET.lock().unwrap() = Some(target);
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    for _ in 0..3 {
        schedule.run_once(&mut world);
    }

    assert!(
        !CRIT_OVERLAP.load(Ordering::SeqCst),
        "conflicting declared nodes overlapped"
    );
    // No lost update across 3 frames x 2 writers of the racy RMW.
    assert_eq!(world.get_component::<Health>(target).unwrap().value, 6);
    *CRIT_TARGET.lock().unwrap() = None;
}

// ---- Declared + exclusive mix: ordered, deterministic, no double-run --------

static MIX_LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
