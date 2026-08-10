use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_core::{ComponentTypeId, RemovalPolicy};

use super::{ComponentHook, World};

#[derive(Default)]
struct Required;

#[derive(Default)]
struct Dependent;

#[derive(Default)]
struct Leaf;

#[derive(Default)]
struct Middle;

#[derive(Default)]
struct Root;

struct FirstRequirement;

struct SecondRequirement;

struct DualDependent;

#[derive(Clone, Copy)]
struct Multi(u32);

struct PanicDrop(Arc<AtomicUsize>);

struct CountDrop(Arc<AtomicUsize>);

struct DropA(Arc<AtomicUsize>);

struct DropB(Arc<AtomicUsize>);

impl Drop for CountDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for DropA {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for DropB {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for PanicDrop {
    fn drop(&mut self) {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            panic!("intentional component drop panic");
        }
    }
}

fn world_with_requirement(policy: RemovalPolicy) -> World {
    let mut world = World::new();
    world.register_component::<Required>("Required");
    world.register_component::<Dependent>("Dependent");
    assert!(world.component_registry_mut().add_required::<Required>(
        ComponentTypeId::of::<Dependent>(),
        "Required",
        policy,
    ));
    world.component_registry_mut().rebuild_required_by();
    world
}

#[test]
fn batch_removal_prevalidates_before_storage_changes() {
    let mut world = world_with_requirement(RemovalPolicy::Prevent);
    let entity = world.spawn();
    world.add_component(entity, Dependent);
    let epoch = world.structural_epoch();
    let archetype = world.entity_meta(entity).archetype_id;

    let result = world.remove_components_by_id(entity, &[ComponentTypeId::of::<Required>()]);

    assert_eq!(
        result,
        Err("cannot remove: required by dependent component")
    );
    assert_eq!(world.structural_epoch(), epoch);
    assert_eq!(world.entity_meta(entity).archetype_id, archetype);
    assert!(world.get_component::<Required>(entity).is_some());
    assert!(world.get_component::<Dependent>(entity).is_some());
}

#[test]
fn batch_removal_resolves_prevent_against_final_set() {
    let mut world = world_with_requirement(RemovalPolicy::Prevent);
    let entity = world.spawn();
    world.add_component(entity, Dependent);
    let epoch = world.structural_epoch();

    let removed = world
        .remove_components_by_id(
            entity,
            &[
                ComponentTypeId::of::<Required>(),
                ComponentTypeId::of::<Dependent>(),
                ComponentTypeId::of::<Required>(),
            ],
        )
        .expect("the final set removes both sides of the requirement");

    assert_eq!(removed, 2);
    assert_eq!(world.structural_epoch(), epoch + 1);
    assert!(world.get_component::<Required>(entity).is_none());
    assert!(world.get_component::<Dependent>(entity).is_none());
}

#[test]
fn batch_removal_resolves_transitive_cascade_once() {
    let mut world = World::new();
    world.register_component::<Leaf>("Leaf");
    world.register_component::<Middle>("Middle");
    world.register_component::<Root>("Root");
    assert!(world.component_registry_mut().add_required::<Middle>(
        ComponentTypeId::of::<Root>(),
        "Middle",
        RemovalPolicy::Cascade,
    ));
    assert!(world.component_registry_mut().add_required::<Leaf>(
        ComponentTypeId::of::<Middle>(),
        "Leaf",
        RemovalPolicy::Cascade,
    ));
    world.component_registry_mut().rebuild_required_by();
    let entity = world.spawn();
    world.add_component(entity, Root);
    let epoch = world.structural_epoch();

    let removed = world
        .remove_components_by_id(entity, &[ComponentTypeId::of::<Leaf>()])
        .expect("cascade is valid");

    assert_eq!(removed, 3);
    assert_eq!(world.structural_epoch(), epoch + 1);
    assert!(world.get_component::<Leaf>(entity).is_none());
    assert!(world.get_component::<Middle>(entity).is_none());
    assert!(world.get_component::<Root>(entity).is_none());
}

#[test]
fn batch_removal_closes_cascades_before_validating_prevent_edges() {
    let mut world = World::new();
    world.register_component::<FirstRequirement>("FirstRequirement");
    world.register_component::<SecondRequirement>("SecondRequirement");
    world.register_component::<DualDependent>("DualDependent");
    let first = ComponentTypeId::of::<FirstRequirement>();
    let second = ComponentTypeId::of::<SecondRequirement>();
    let (prevent_requirement, cascade_requirement) = if first < second {
        (first, second)
    } else {
        (second, first)
    };
    let entity = world.spawn();
    world.add_component(entity, FirstRequirement);
    world.add_component(entity, SecondRequirement);
    world.add_component(entity, DualDependent);
    // SAFETY: Both requirement ids identify registered `Send + Sync`
    // concrete types and neither requirement produces default bytes.
    unsafe {
        assert!(world.component_registry_mut().add_required_by_id(
            ComponentTypeId::of::<DualDependent>(),
            prevent_requirement,
            "PreventRequirement",
            None,
            RemovalPolicy::Prevent,
        ));
        assert!(world.component_registry_mut().add_required_by_id(
            ComponentTypeId::of::<DualDependent>(),
            cascade_requirement,
            "CascadeRequirement",
            None,
            RemovalPolicy::Cascade,
        ));
    }
    world.component_registry_mut().rebuild_required_by();

    let removed = world
        .remove_components_by_id(entity, &[prevent_requirement, cascade_requirement])
        .expect("cascade removes the dependent before Prevent validation");

    assert_eq!(removed, 3);
    assert!(world.get_component::<FirstRequirement>(entity).is_none());
    assert!(world.get_component::<SecondRequirement>(entity).is_none());
    assert!(world.get_component::<DualDependent>(entity).is_none());
}

#[test]
fn batch_removal_hooks_observe_final_set_in_stable_type_order() {
    let mut world = World::new();
    world.register_component::<Required>("Required");
    world.register_component::<Dependent>("Dependent");
    let observations = Arc::new(Mutex::new(Vec::new()));
    for (type_id, label) in [
        (ComponentTypeId::of::<Required>(), "required"),
        (ComponentTypeId::of::<Dependent>(), "dependent"),
    ] {
        let observations = Arc::clone(&observations);
        world.on_remove(
            type_id,
            ComponentHook {
                label: "observe_batch_final_set",
                callback: Arc::new(move |world, entity| {
                    observations.lock().expect("observation lock").push((
                        label,
                        world.has_component_by_id(entity, ComponentTypeId::of::<Required>()),
                        world.has_component_by_id(entity, ComponentTypeId::of::<Dependent>()),
                    ));
                }),
            },
        );
    }
    let entity = world.spawn();
    world.add_component(entity, Required);
    world.add_component(entity, Dependent);

    world
        .remove_components_by_id(
            entity,
            &[
                ComponentTypeId::of::<Dependent>(),
                ComponentTypeId::of::<Required>(),
            ],
        )
        .expect("batch removal succeeds");

    let mut expected = [
        (ComponentTypeId::of::<Required>(), "required"),
        (ComponentTypeId::of::<Dependent>(), "dependent"),
    ];
    expected.sort_unstable_by_key(|(type_id, _)| *type_id);
    let observations = observations.lock().expect("observation lock");
    assert_eq!(
        observations.as_slice(),
        &[(expected[0].1, false, false), (expected[1].1, false, false),]
    );
}

#[test]
fn batch_removal_preserves_multi_instance_hook_contract() {
    let mut world = World::new();
    world.register_component::<Multi>("Multi");
    let type_id = ComponentTypeId::of::<Multi>();
    let observations = Arc::new(Mutex::new(Vec::new()));
    let hook_observations = Arc::clone(&observations);
    world.on_remove(
        type_id,
        ComponentHook {
            label: "observe_multi_removal",
            callback: Arc::new(move |world, entity| {
                hook_observations.lock().expect("observation lock").push((
                    world.has_component_by_id(entity, type_id),
                    world.multi_instance_map().extra_count(entity, type_id),
                ));
            }),
        },
    );
    let entity = world.spawn();
    world.add_instance(entity, Multi(1));
    world.add_instance(entity, Multi(2));
    world.add_instance(entity, Multi(3));

    let removed = world
        .remove_components_by_id(entity, &[type_id])
        .expect("batch removal succeeds");

    assert_eq!(removed, 1);
    assert_eq!(
        *observations.lock().expect("observation lock"),
        [(false, 2), (false, 0)]
    );
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 0);
    assert!(world.get_component::<Multi>(entity).is_none());
}

#[test]
fn batch_removal_leaves_world_consistent_when_removed_value_drop_panics() {
    let mut world = World::new();
    world.register_component::<PanicDrop>("PanicDrop");
    world.register_component::<Multi>("Multi");
    let drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, PanicDrop(Arc::clone(&drops)));
    world.add_component(entity, Multi(41));

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.remove_components_by_id(entity, &[ComponentTypeId::of::<PanicDrop>()]);
    }));

    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(world.is_alive(entity));
    assert!(world.get_component::<PanicDrop>(entity).is_none());
    assert_eq!(
        world.get_component::<Multi>(entity).expect("retained").0,
        41
    );
    assert!(world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn batch_removal_combines_drops_swapped_metadata_and_final_hooks() {
    let mut world = World::new();
    world.register_component::<DropA>("DropA");
    world.register_component::<DropB>("DropB");
    world.register_component::<Multi>("Multi");
    let drops_a = Arc::new(AtomicUsize::new(0));
    let drops_b = Arc::new(AtomicUsize::new(0));
    let observations = Arc::new(Mutex::new(Vec::new()));
    for type_id in [
        ComponentTypeId::of::<DropA>(),
        ComponentTypeId::of::<DropB>(),
    ] {
        let observations = Arc::clone(&observations);
        world.on_remove(
            type_id,
            ComponentHook {
                label: "observe_final_batch",
                callback: Arc::new(move |world, entity| {
                    observations.lock().expect("observation lock").push((
                        world.has_component_by_id(entity, ComponentTypeId::of::<DropA>()),
                        world.has_component_by_id(entity, ComponentTypeId::of::<DropB>()),
                        world.get_component::<Multi>(entity).map(|value| value.0),
                    ));
                }),
            },
        );
    }

    let removed_entity = world.spawn();
    world.add_component(removed_entity, DropA(Arc::clone(&drops_a)));
    world.add_component(removed_entity, DropB(Arc::clone(&drops_b)));
    world.add_component(removed_entity, Multi(11));
    let swapped_entity = world.spawn();
    world.add_component(swapped_entity, DropA(Arc::new(AtomicUsize::new(0))));
    world.add_component(swapped_entity, DropB(Arc::new(AtomicUsize::new(0))));
    world.add_component(swapped_entity, Multi(22));

    let removed = world
        .remove_components_by_id(
            removed_entity,
            &[
                ComponentTypeId::of::<DropB>(),
                ComponentTypeId::of::<DropA>(),
            ],
        )
        .expect("batch removal succeeds");

    assert_eq!(removed, 2);
    assert_eq!(drops_a.load(Ordering::SeqCst), 1);
    assert_eq!(drops_b.load(Ordering::SeqCst), 1);
    assert_eq!(
        world
            .get_component::<Multi>(removed_entity)
            .expect("retained")
            .0,
        11
    );
    assert_eq!(
        world
            .get_component::<Multi>(swapped_entity)
            .expect("swapped")
            .0,
        22
    );
    assert_eq!(
        observations.lock().expect("observation lock").as_slice(),
        &[(false, false, Some(11)), (false, false, Some(11))]
    );
}

#[test]
fn scalar_dynamic_add_stages_pointer_that_aliases_growing_target_table() {
    let mut world = World::new();
    world.register_component::<Required>("Required");
    world.register_component::<Multi>("Multi");
    let multi_id = ComponentTypeId::of::<Multi>();
    let mut target_entities = Vec::new();
    for value in 10..14 {
        let entity = world.spawn();
        world.add_component(entity, Required);
        world.add_component(entity, Multi(value));
        target_entities.push(entity);
    }
    let source = world.spawn();
    world.add_component(source, Required);
    let aliased = world
        .get_component_ptr_by_id(target_entities[0], multi_id)
        .expect("target value exists");

    unsafe {
        world
            .add_component_by_id(source, multi_id, aliased, std::mem::size_of::<Multi>())
            .expect("aliased add succeeds");
    }

    assert_eq!(world.get_component::<Multi>(source).expect("added").0, 10);
    for (offset, entity) in target_entities.into_iter().enumerate() {
        assert_eq!(
            world.get_component::<Multi>(entity).expect("retained").0,
            10 + offset as u32
        );
    }
}

#[test]
fn direct_transfer_preserves_retained_ownership() {
    let mut world = World::new();
    world.register_component::<CountDrop>("CountDrop");
    world.register_component::<Required>("Required");
    world.register_component::<Dependent>("Dependent");
    let drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, CountDrop(Arc::clone(&drops)));
    world.add_component(entity, Required);
    world.add_component(entity, Dependent);

    assert!(world.remove_component::<Required>(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(world.remove_component::<Dependent>(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn scalar_removal_leaves_world_consistent_when_drop_panics() {
    let mut world = World::new();
    world.register_component::<PanicDrop>("PanicDrop");
    world.register_component::<Multi>("Multi");
    let drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, PanicDrop(Arc::clone(&drops)));
    world.add_component(entity, Multi(51));
    let epoch = world.structural_epoch();

    let result = catch_unwind(AssertUnwindSafe(|| {
        world.remove_component::<PanicDrop>(entity);
    }));

    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(world.structural_epoch(), epoch + 1);
    assert!(world.is_alive(entity));
    assert!(world.get_component::<PanicDrop>(entity).is_none());
    assert_eq!(
        world.get_component::<Multi>(entity).expect("retained").0,
        51
    );
    assert!(world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn scalar_removal_hook_can_restore_requirement_before_cascade() {
    let mut world = world_with_requirement(RemovalPolicy::Cascade);
    let required = ComponentTypeId::of::<Required>();
    world.on_remove(
        required,
        ComponentHook {
            label: "restore_requirement",
            callback: Arc::new(|world, entity| world.add_component(entity, Required)),
        },
    );
    let entity = world.spawn();
    world.add_component(entity, Dependent);

    assert_eq!(world.remove_component_by_id(entity, required), Ok(true));
    assert!(world.get_component::<Required>(entity).is_some());
    assert!(world.get_component::<Dependent>(entity).is_some());
}

#[test]
fn scalar_removal_hook_can_despawn_before_cascade() {
    let mut world = world_with_requirement(RemovalPolicy::Cascade);
    let required = ComponentTypeId::of::<Required>();
    world.on_remove(
        required,
        ComponentHook {
            label: "despawn_during_removal",
            callback: Arc::new(|world, entity| {
                world.despawn(entity);
            }),
        },
    );
    let entity = world.spawn();
    world.add_component(entity, Dependent);

    assert_eq!(world.remove_component_by_id(entity, required), Ok(true));
    assert!(!world.is_alive(entity));
}

#[test]
fn batch_removal_stress_preserves_retained_values() {
    const ENTITY_COUNT: usize = 16_384;

    let mut world = World::new();
    world.register_component::<Required>("Required");
    world.register_component::<Dependent>("Dependent");
    world.register_component::<Multi>("Multi");
    let mut entities = Vec::with_capacity(ENTITY_COUNT);
    for index in 0..ENTITY_COUNT {
        let entity = world.spawn();
        world.add_component(entity, Required);
        world.add_component(entity, Dependent);
        world.add_component(entity, Multi(index as u32));
        entities.push(entity);
    }
    let remove = [
        ComponentTypeId::of::<Required>(),
        ComponentTypeId::of::<Dependent>(),
    ];

    for &entity in &entities {
        assert_eq!(world.remove_components_by_id(entity, &remove), Ok(2));
    }

    let checksum: u64 = entities
        .iter()
        .map(|entity| u64::from(world.get_component::<Multi>(*entity).expect("retained").0))
        .sum();
    assert_eq!(
        checksum,
        (ENTITY_COUNT as u64 - 1) * ENTITY_COUNT as u64 / 2
    );
}
