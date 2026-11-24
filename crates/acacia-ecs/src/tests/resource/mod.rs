use super::*;

struct Score(u32);
impl Resource for Score {}

struct Name(&'static str);
impl Resource for Name {}

#[test]
fn insert_and_get_resource() {
    let mut resources = Resources::new();
    resources.insert(Score(42));
    assert_eq!(resources.borrow::<Score>().unwrap().0, 42);
}

#[test]
fn get_mut_modifies_in_place() {
    let mut resources = Resources::new();
    resources.insert(Score(10));
    resources.get_mut::<Score>().unwrap().0 = 99;
    assert_eq!(resources.borrow::<Score>().unwrap().0, 99);
}

#[test]
#[should_panic(expected = "Score")]
fn get_refuses_a_live_exclusive_borrow() {
    let mut resources = Resources::new();
    resources.insert(Score(1));
    let _write = resources.borrow_mut::<Score>().unwrap();
    let _ = resources.borrow::<Score>();
}

#[test]
fn get_after_the_exclusive_borrow_is_released() {
    let mut resources = Resources::new();
    resources.insert(Score(1));
    {
        let mut write = resources.borrow_mut::<Score>().unwrap();
        write.0 = 5;
    }
    assert_eq!(resources.borrow::<Score>().unwrap().0, 5);
}

#[test]
fn remove_returns_value() {
    let mut resources = Resources::new();
    resources.insert(Score(7));
    let removed = resources.remove::<Score>().unwrap();
    assert_eq!(removed.0, 7);
    assert!(resources.borrow::<Score>().is_none());
}

#[test]
fn contains_true_and_false() {
    let mut resources = Resources::new();
    assert!(!resources.contains::<Score>());
    resources.insert(Score(1));
    assert!(resources.contains::<Score>());
}

#[test]
fn missing_resource_returns_none() {
    let resources = Resources::new();
    assert!(resources.borrow::<Score>().is_none());
}

#[test]
fn removing_a_resource_leaves_the_others_reachable() {
    let mut resources = Resources::new();
    resources.insert(Score(1));
    resources.insert(Name("player"));
    resources.get_mut::<Score>().unwrap().0 = 2;
    // This moves the other resource into the position just remembered.
    assert_eq!(resources.remove::<Score>().unwrap().0, 2);
    assert!(resources.get_mut::<Score>().is_none());
    assert_eq!(resources.get_mut::<Name>().unwrap().0, "player");
    assert_eq!(resources.borrow::<Name>().unwrap().0, "player");
    assert_eq!(resources.remove::<Name>().unwrap().0, "player");
    assert!(resources.get_mut::<Name>().is_none());
    resources.insert(Score(3));
    assert_eq!(resources.get_mut::<Score>().unwrap().0, 3);
}

#[test]
fn multiple_resource_types_coexist() {
    let mut resources = Resources::new();
    resources.insert(Score(100));
    resources.insert(Name("player"));
    assert_eq!(resources.borrow::<Score>().unwrap().0, 100);
    assert_eq!(resources.borrow::<Name>().unwrap().0, "player");
}

#[test]
#[should_panic(expected = "Score")]
fn conflicting_resource_borrow_panics_with_type_name() {
    let mut resources = Resources::new();
    resources.insert(Score(1));
    let _read = resources.borrow::<Score>().unwrap();
    let _write = resources.borrow_mut::<Score>();
}

#[test]
#[should_panic(expected = "Score")]
fn shared_read_guard_blocks_exclusive_borrow_while_live() {
    let mut world = crate::world::World::new();
    world.insert_resource(Score(1));
    let _read = world.get_resource::<Score>().unwrap();
    let _write = world.resources().borrow_mut::<Score>();
}

// -- clone_cloneable tests --

#[derive(Clone)]
struct Level(u32);
impl Resource for Level {}

// Non-Clone resource to verify it is skipped.
struct GpuHandle {
    _id: u64,
}
impl Resource for GpuHandle {}

#[test]
fn clone_cloneable_copies_cloneable_resources() {
    let mut resources = Resources::new();
    resources.insert_cloneable(Level(5));
    let cloned = resources.clone_cloneable();
    assert_eq!(cloned.borrow::<Level>().unwrap().0, 5);
}

#[test]
fn clone_cloneable_skips_non_cloneable_resources() {
    let mut resources = Resources::new();
    resources.insert(GpuHandle { _id: 42 });
    resources.insert_cloneable(Level(3));
    let cloned = resources.clone_cloneable();
    // Non-cloneable resource is silently skipped.
    assert!(!cloned.contains::<GpuHandle>());
    // Cloneable resource is present.
    assert_eq!(cloned.borrow::<Level>().unwrap().0, 3);
}

#[test]
fn clone_cloneable_produces_independent_copy() {
    let mut resources = Resources::new();
    resources.insert_cloneable(Level(10));
    let cloned = resources.clone_cloneable();
    // Mutate the original.
    resources.get_mut::<Level>().unwrap().0 = 999;
    // The clone is unaffected.
    assert_eq!(cloned.borrow::<Level>().unwrap().0, 10);
}

#[test]
fn insert_cloneable_get_and_get_mut_work() {
    let mut resources = Resources::new();
    resources.insert_cloneable(Level(1));
    assert_eq!(resources.borrow::<Level>().unwrap().0, 1);
    resources.get_mut::<Level>().unwrap().0 = 42;
    assert_eq!(resources.borrow::<Level>().unwrap().0, 42);
}

#[test]
fn insert_cloneable_remove_works() {
    let mut resources = Resources::new();
    resources.insert_cloneable(Level(7));
    let removed = resources.remove::<Level>().unwrap();
    assert_eq!(removed.0, 7);
    assert!(!resources.contains::<Level>());
}

#[test]
fn clone_cloneable_empty_is_empty() {
    let resources = Resources::new();
    let cloned = resources.clone_cloneable();
    assert!(!cloned.contains::<Level>());
}
