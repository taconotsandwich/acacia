use acacia_app::Time;
use acacia_ecs::{Component, Schedule, World, WorldAccess};
use acacia_script_host::{access::ResourceAccessRegistry, registry::NativeScriptRegistry};
use acacia_script_host::{behavior::BehaviorStatus, behavior::Behaviors, behavior::install_behavior_systems};
use acacia_script_rs::script::{Behavior, BehaviorInput, BehaviorStep, ScriptCtx, Wait, script};
use acacia_scripting_core::ScriptTypeId;
use std::sync::Arc;

#[script(access(resource_read(Time)))]
#[derive(Clone, Default)]
struct Sequence {
    #[field]
    stage: u32,
}
impl Behavior for Sequence {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, _: BehaviorInput) -> BehaviorStep {
        self.stage += 1;
        if self.stage == 1 {
            Wait::next_frame()
        } else {
            BehaviorStep::COMPLETE
        }
    }
}

#[test]
fn the_script_macro_registers_and_executes_typed_behavior_state() {
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    let id = ScriptTypeId::from_name(Sequence::name());
    assert!(registry.get(id).unwrap().behavior().is_some());
    let mut world = World::new();
    acacia_script_host::storage::register_script_components(&mut world, &mut registry).unwrap();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<Time>();
    registry.set_resource_access(resources);
    acacia_script_host::access::resolve_script_access(&world, &mut registry).unwrap();
    let cid = registry.get(id).unwrap().component_type_id().unwrap();
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(entity, cid, Box::new(Sequence::default()))
        .unwrap();
    let handle = world.get_component::<Behaviors>(entity).unwrap().start(cid);
    let mut schedule = Schedule::new();
    install_behavior_systems(&mut schedule, Arc::new(registry));
    schedule.run_once(&mut world);
    assert_eq!(handle.status(), BehaviorStatus::Running);
    assert_eq!(
        acacia_script_host::access::read_component::<Sequence>(WorldAccess::from_shared(&world), entity, cid)
            .unwrap()
            .stage,
        1
    );
    acacia_app::engine::TimeState::of_mut(&mut world.get_resource_mut::<Time>().unwrap()).set_frame_count(1);
    schedule.run_once(&mut world);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
    assert_eq!(
        acacia_script_host::access::read_component::<Sequence>(WorldAccess::from_shared(&world), entity, cid)
            .unwrap()
            .stage,
        2
    );
}
