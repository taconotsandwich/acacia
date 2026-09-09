use alloc::boxed::Box;
use alloc::sync::Arc;
use core::future::pending;
use core::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{Component, ComponentTypeId, Entity, Schedule, World};

use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields};
use crate::coroutine::{install_coroutine_systems, pump_coroutines, CoroutinePhase, Coroutines};
use crate::test_support::{cid_of, record, registry_of, script, stage, world_with_columns};
use crate::{
    CoroutineHandle, CoroutineStatus, NativeScriptRegistry, ScriptCtx, Start, TimeResource,
};

#[derive(Clone, Default)]
struct Starter {
    steps: u32,
    handle: Option<CoroutineHandle>,
}

impl Component for Starter {
    fn name() -> &'static str {
        "coroutines::Starter"
    }
}

impl DeserializeFields for Starter {
    fn acacia_deserialize_fields(
        &mut self,
        _: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Start for Starter {
    fn start(&mut self, context: &mut ScriptCtx) {
        self.handle = Some(context.spawn_coroutine(|co| async move {
            co.with_world(|world| world.get_mut::<Starter>().unwrap().steps += 1)
                .await;
            co.next_frame().await;
            co.with_world(|world| world.get_mut::<Starter>().unwrap().steps += 1)
                .await;
            pending::<()>().await;
        }));
    }
}

fn setup(declared: bool) -> (World, NativeScriptRegistry, Entity, ComponentTypeId) {
    let mut record = record!(Starter, Starter::name());
    static READ_TIME: [crate::registry::records::AccessName; 1] =
        [crate::__private::access_name("TimeResource")];
    if declared {
        record.resource_reads = crate::__private::access_list(&READ_TIME);
    }
    let mut registry = registry_of(&[record]);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<acacia_ecs::Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    world.insert_resource(TimeResource::default());
    if declared {
        let mut resources = crate::ResourceAccessRegistry::new();
        resources.register::<TimeResource>();
        registry.set_resource_access(resources);
        crate::resolve_script_access(&world, &mut registry).unwrap();
    }
    let entity = world.spawn();
    stage(&mut world, entity, &[(Starter::name(), b"", true)]);
    assert_eq!(
        crate::attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    let cid = cid_of(&registry, Starter::name());
    (world, registry, entity, cid)
}

fn pump(world: &mut World, registry: &NativeScriptRegistry, frame: u64) {
    world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .frame_count = frame;
    let report = pump_coroutines(world, registry, CoroutinePhase::Update);
    assert!(report.failures.is_empty(), "{report:?}");
}

#[test]
fn start_spawns_a_task_that_pauses_for_script_disable_and_inactive_ancestors() {
    let (mut world, registry, entity, cid) = setup(false);
    assert_eq!(crate::run_native_update(&mut world, &registry).started, 1);
    let handle = script::<Starter>(&world, entity, cid)
        .handle
        .clone()
        .unwrap();
    pump(&mut world, &registry, 0);
    assert_eq!(script::<Starter>(&world, entity, cid).steps, 1);
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, false);
    pump(&mut world, &registry, 1);
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, true);
    let parent = world.spawn();
    world.set_parent(entity, parent);
    world.set_active(parent, false);
    pump(&mut world, &registry, 2);
    assert_eq!(script::<Starter>(&world, entity, cid).steps, 1);
    world.set_active(parent, true);
    pump(&mut world, &registry, 3);
    assert_eq!(script::<Starter>(&world, entity, cid).steps, 2);
    world.despawn(entity);
    assert_eq!(handle.status(), CoroutineStatus::Cancelled);
}

#[test]
fn removal_cancels_before_reattachment_and_the_new_attachment_runs_independently() {
    let (mut world, registry, entity, cid) = setup(false);
    crate::run_native_update(&mut world, &registry);
    let old = script::<Starter>(&world, entity, cid)
        .handle
        .clone()
        .unwrap();
    assert!(world.remove_component_by_id(entity, cid).unwrap());
    assert_eq!(old.status(), CoroutineStatus::Cancelled);
    assert!(world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .is_empty());
    world
        .add_boxed_component_by_id(entity, cid, Box::new(Starter::default()))
        .unwrap();
    let fresh = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| async {});
    pump(&mut world, &registry, 1);
    assert_eq!(fresh.status(), CoroutineStatus::Completed);
    assert_eq!(old.status(), CoroutineStatus::Cancelled);
}

#[test]
fn declared_start_can_enqueue_without_a_world_or_coroutine_column_write() {
    let (mut world, registry, entity, cid) = setup(true);
    let registry = Arc::new(registry);
    let mut schedule = Schedule::new();
    assert_eq!(
        crate::install_declared_script_nodes(&mut schedule, &registry),
        1
    );
    install_coroutine_systems(&mut schedule, registry.clone());
    schedule.run_once(&mut world);
    assert_eq!(script::<Starter>(&world, entity, cid).steps, 1);
    world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .frame_count = 1;
    schedule.run_once(&mut world);
    assert_eq!(script::<Starter>(&world, entity, cid).steps, 2);
}

#[test]
fn cancelling_a_parent_leaves_its_flat_child_alive_until_the_owner_is_removed() {
    let (mut world, registry, entity, cid) = setup(false);
    let child_handle = Arc::new(Mutex::new(None));
    let output = child_handle.clone();
    let child_steps = Arc::new(AtomicUsize::new(0));
    let steps = child_steps.clone();
    let parent = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            let child = co
                .spawn_coroutine(move |_| async move {
                    steps.fetch_add(1, Ordering::SeqCst);
                    pending::<()>().await;
                })
                .await;
            *output.lock() = Some(child);
            pending::<()>().await;
        });
    pump(&mut world, &registry, 0);
    assert_eq!(child_steps.load(Ordering::SeqCst), 0);
    parent.cancel();
    pump(&mut world, &registry, 1);
    assert_eq!(parent.status(), CoroutineStatus::Cancelled);
    assert_eq!(child_steps.load(Ordering::SeqCst), 1);
    let child = child_handle.lock().clone().unwrap();
    assert_eq!(child.status(), CoroutineStatus::Running);
    world.remove_component_by_id(entity, cid).unwrap();
    assert_eq!(child.status(), CoroutineStatus::Cancelled);
}

#[test]
fn a_coroutine_can_disable_its_owner_and_resumes_only_after_reenable() {
    let (mut world, registry, entity, cid) = setup(false);
    let steps = Arc::new(AtomicUsize::new(0));
    let seen = steps.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity)
                .with_world(|world| world.set_script_enabled(false))
                .await;
            seen.fetch_add(1, Ordering::SeqCst);
        });
    pump(&mut world, &registry, 0);
    pump(&mut world, &registry, 1);
    assert_eq!(steps.load(Ordering::SeqCst), 0);
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, true);
    pump(&mut world, &registry, 2);
    assert_eq!(steps.load(Ordering::SeqCst), 1);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}
