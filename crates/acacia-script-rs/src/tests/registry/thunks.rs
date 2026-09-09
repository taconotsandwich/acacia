static DROP_SPY_COUNT: AtomicUsize = AtomicUsize::new(0);
#[derive(Default, Clone)]
struct DropSpy {
    _armed: bool,
}
impl Drop for DropSpy {
    fn drop(&mut self) {
        DROP_SPY_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn constructed_value_runs_its_destructor() {
    let record = crate::__private::make_record::<DropSpy>(
        "test_game::DropSpy",
        crate::__private::deserialize_thunk::<DropSpy>,
        [None; 11],
        [&[]; 5],
        &[],
    );
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(&[record], None).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::DropSpy"))
        .unwrap();
    let before = DROP_SPY_COUNT.load(Ordering::SeqCst);
    let instance = (entry.construct())();
    assert!(instance.is::<DropSpy>());
    assert_eq!(DROP_SPY_COUNT.load(Ordering::SeqCst), before);
    drop(instance);
    assert_eq!(DROP_SPY_COUNT.load(Ordering::SeqCst), before + 1);
}

static CLONE_DROP_COUNT: AtomicUsize = AtomicUsize::new(0);
#[derive(Default, Clone)]
struct Heapy {
    tag: String,
}
impl Drop for Heapy {
    fn drop(&mut self) {
        CLONE_DROP_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn registered_column_clones_heap_values_independently() {
    let record = crate::__private::make_record::<Heapy>(
        "test_game::Heapy",
        crate::__private::deserialize_thunk::<Heapy>,
        [None; 11],
        [&[]; 5],
        &[],
    );
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(&[record], None).unwrap();
    let mut world = World::new();
    crate::register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::Heapy"))
        .unwrap();
    let id = entry.component_type_id().unwrap();
    let entity = world.spawn();
    CLONE_DROP_COUNT.store(0, Ordering::SeqCst);
    let mut instance = (entry.construct())();
    instance
        .downcast_mut::<Heapy>()
        .unwrap()
        .tag
        .push_str("original");
    world
        .add_boxed_component_by_id(entity, id, instance)
        .unwrap();
    let mut cloned = world.snapshot();
    {
        let cell = WorldAccess::from_world(&mut world);
        let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
        row.typed_mut::<Heapy>().unwrap().tag.push_str("-mutated");
        assert_eq!(row.typed_mut::<Heapy>().unwrap().tag, "original-mutated");
    }
    {
        let cell = WorldAccess::from_world(&mut cloned);
        let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
        assert_eq!(row.typed_mut::<Heapy>().unwrap().tag, "original");
    }
    drop(world);
    drop(cloned);
    assert_eq!(CLONE_DROP_COUNT.load(Ordering::SeqCst), 2);
}
