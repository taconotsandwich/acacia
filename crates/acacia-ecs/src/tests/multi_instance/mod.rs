use core::alloc::Layout;

use acacia_core::{CloneFn, ComponentInfo, DropFn};

use super::*;

fn entity(index: u32, gen: u32) -> Entity {
    Entity::new(index, gen)
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct TestComp {
    value: u32,
}

fn test_info(
    type_id: ComponentTypeId,
    drop_fn: Option<DropFn>,
    clone_fn: Option<CloneFn>,
) -> ComponentInfo {
    ComponentInfo {
        type_id,
        layout: Layout::new::<u32>(),
        drop_fn,
        clone_supported: clone_fn.is_some(),
        clone_fn,
        name: "TestComp",
        byte_accessible: true,
        required_components: Vec::new(),
    }
}

fn owned_test_comp(
    base: ComponentTypeId,
    value: TestComp,
    clone_fn: Option<CloneFn>,
) -> OwnedValue {
    OwnedValue::from_bytes(&test_info(base, None, clone_fn), &value.value.to_ne_bytes())
}

#[test]
fn push_and_get_extras() {
    let mut map = MultiInstanceMap::new();
    let e = entity(0, 1);
    let base = ComponentTypeId::next_dynamic();

    map.register(
        base,
        ColumnRegistration::raw(base, Layout::new::<TestComp>(), None, None),
    );

    let a = TestComp { value: 10 };
    let b = TestComp { value: 20 };
    assert_eq!(
        map.push_extra_erased(e, base, owned_test_comp(base, a, None)),
        0
    );
    assert_eq!(
        map.push_extra_erased(e, base, owned_test_comp(base, b, None)),
        1
    );

    assert_eq!(map.extra_count(e, base), 2);

    let bytes0 = map.get_extra(e, base, 0).unwrap();
    let bytes1 = map.get_extra(e, base, 1).unwrap();
    assert_eq!(bytes0, 10u32.to_ne_bytes());
    assert_eq!(bytes1, 20u32.to_ne_bytes());
}

#[test]
fn remove_extra_swap_removes() {
    let mut map = MultiInstanceMap::new();
    let e = entity(1, 1);
    let base = ComponentTypeId::next_dynamic();

    map.register(
        base,
        ColumnRegistration::raw(base, Layout::new::<TestComp>(), None, None),
    );

    let vals = [
        TestComp { value: 1 },
        TestComp { value: 2 },
        TestComp { value: 3 },
    ];
    for v in &vals {
        map.push_extra_erased(e, base, owned_test_comp(base, *v, None));
    }

    // Remove index 0 (value 1) — value 3 moves to index 0.
    assert!(map.remove_extra(e, base, 0));
    assert_eq!(map.extra_count(e, base), 2);

    let bytes0 = map.get_extra(e, base, 0).unwrap();
    let bytes1 = map.get_extra(e, base, 1).unwrap();
    assert_eq!(bytes0, 3u32.to_ne_bytes());
    assert_eq!(bytes1, 2u32.to_ne_bytes());
}

#[test]
fn remove_extra_cleans_empty() {
    let mut map = MultiInstanceMap::new();
    let e = entity(2, 1);
    let base = ComponentTypeId::next_dynamic();

    map.register(
        base,
        ColumnRegistration::raw(base, Layout::new::<TestComp>(), None, None),
    );

    let v = TestComp { value: 42 };
    map.push_extra_erased(e, base, owned_test_comp(base, v, None));

    assert!(map.remove_extra(e, base, 0));
    assert_eq!(map.extra_count(e, base), 0);
    assert!(map.entity_base_types(e).is_empty());
}

#[test]
fn remove_entity_cleans_all() {
    let mut map = MultiInstanceMap::new();
    let e = entity(3, 1);
    let base_a = ComponentTypeId::next_dynamic();
    let base_b = ComponentTypeId::next_dynamic();

    map.register(
        base_a,
        ColumnRegistration::raw(base_a, Layout::new::<TestComp>(), None, None),
    );
    map.register(
        base_b,
        ColumnRegistration::raw(base_b, Layout::new::<TestComp>(), None, None),
    );

    let v = TestComp { value: 1 };
    map.push_extra_erased(e, base_a, owned_test_comp(base_a, v, None));
    map.push_extra_erased(e, base_b, owned_test_comp(base_b, v, None));

    map.remove_entity(e);

    assert_eq!(map.extra_count(e, base_a), 0);
    assert_eq!(map.extra_count(e, base_b), 0);
    assert!(map.entity_base_types(e).is_empty());
}

#[test]
fn remove_out_of_range() {
    let mut map = MultiInstanceMap::new();
    let e = entity(4, 1);
    let base = ComponentTypeId::next_dynamic();

    map.register(
        base,
        ColumnRegistration::raw(base, Layout::new::<TestComp>(), None, None),
    );

    let v = TestComp { value: 1 };
    map.push_extra_erased(e, base, owned_test_comp(base, v, None));

    assert!(!map.remove_extra(e, base, 5));
}

#[test]
fn no_extras_returns_zero() {
    let map = MultiInstanceMap::new();
    let e = entity(5, 1);
    let base = ComponentTypeId::next_dynamic();

    assert_eq!(map.extra_count(e, base), 0);
    assert!(map.get_extra(e, base, 0).is_none());
}

#[test]
fn clone_deep_clones_raw_extras() {
    let mut map = MultiInstanceMap::new();
    let e = entity(6, 1);
    let base = ComponentTypeId::next_dynamic();
    let clone_fn = CloneFn::new(Layout::new::<u32>(), |source, destination| {
        destination.copy_from_slice(source);
    });
    map.register(
        base,
        ColumnRegistration::raw(
            base,
            Layout::new::<TestComp>(),
            None,
            Some(clone_fn.clone()),
        ),
    );

    let value = TestComp { value: 42 };
    map.push_extra_erased(
        e,
        base,
        owned_test_comp(base, value, Some(clone_fn.clone())),
    );

    let cloned = map.clone_deep();
    assert_eq!(cloned.extra_count(e, base), 1);
    let cloned_bytes = cloned
        .get_extra(e, base, 0)
        .expect("cloned extra must exist");
    assert_eq!(cloned_bytes, value.value.to_ne_bytes());
}

#[test]
fn drop_called_on_remove_entity() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering};

    let counter = Arc::new(AtomicU32::new(0));
    let mut map = MultiInstanceMap::new();
    let e = entity(7, 1);
    let base = ComponentTypeId::next_dynamic();

    let drop_counter = Arc::clone(&counter);
    let drop_fn = DropFn::new(Layout::new::<u32>(), move |_| {
        drop_counter.fetch_add(1, Ordering::Relaxed);
    });
    map.register(
        base,
        ColumnRegistration::raw(base, Layout::new::<u32>(), Some(drop_fn.clone()), None),
    );

    for _ in 0..3 {
        let value = OwnedValue::from_bytes(
            &test_info(base, Some(drop_fn.clone()), None),
            &0u32.to_ne_bytes(),
        );
        map.push_extra_erased(e, base, value);
    }

    assert_eq!(counter.load(Ordering::Relaxed), 0);
    map.remove_entity(e);
    assert_eq!(counter.load(Ordering::Relaxed), 3);
}
