use std::sync::Arc;

use acacia_animation_core::CapturedCheckpoint;
use acacia_animation_core::engine::checkpoints::{capture_pending, register_domain, restore_pending};
use acacia_app::{App, MinimalPlugins};
use acacia_core::Entity;
use acacia_ecs::{Component, World};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::checkpoints::{
    acacia_animation_checkpoint_release, acacia_animation_checkpoint_restore, acacia_animation_checkpoint_status,
    install, is_live_handle, issue_domain,
};

const TEST_DOMAIN: u64 = u64::from_be_bytes(*b"FFICKPT0");

#[derive(Clone)]
struct RigState {
    speed: f32,
    pin: Arc<()>,
}

impl Component for RigState {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "RigState"
    }
}

struct CapturedRig {
    entity: Entity,
    speed: f32,
    _pin: Arc<()>,
}

impl CapturedCheckpoint for CapturedRig {
    fn restore(&mut self, world: &mut World) -> Result<(), String> {
        if !world.is_alive(self.entity) {
            return Err("entity is dead".into());
        }
        let mut rig = world
            .get_component_mut::<RigState>(self.entity)
            .ok_or_else(|| "rig missing".to_owned())?;
        rig.speed = self.speed;
        Ok(())
    }
}

fn capture_rig(world: &World, entity: Entity) -> Result<Box<dyn CapturedCheckpoint>, String> {
    let rig = world
        .get_component::<RigState>(entity)
        .ok_or_else(|| "rig missing".to_owned())?;
    Ok(Box::new(CapturedRig {
        entity,
        speed: rig.speed,
        _pin: Arc::clone(&rig.pin),
    }))
}

fn script<R>(world: &mut World, call: impl FnOnce() -> R) -> R {
    enter_world(world, |_| call()).expect("no world is bound")
}

fn scene() -> (App, Entity, Arc<()>) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.world.register_component::<RigState>("RigState");
    register_domain(&mut app.world, TEST_DOMAIN, capture_rig);
    install(&mut app);
    let pin = Arc::new(());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        RigState {
            speed: 2.0,
            pin: Arc::clone(&pin),
        },
    );
    (app, entity, pin)
}

#[test]
fn checkpoint_exports_enforce_generations_world_isolation_and_teardown() {
    crate::register();
    let (mut first, entity, pin) = scene();
    let id = issue_domain(&first.world, entity, TEST_DOMAIN).expect("issue checkpoint");
    assert_eq!(
        script(&mut first.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::NotReady
    );

    let (mut second, second_entity, _) = scene();
    script(&mut second.world, || {
        assert_eq!(acacia_animation_checkpoint_status(id), StatusCode::InvalidArgument);
        assert_eq!(acacia_animation_checkpoint_restore(id), StatusCode::InvalidArgument);
    });
    let second_id = issue_domain(&second.world, second_entity, TEST_DOMAIN).expect("issue second");
    assert_ne!(id, second_id);

    capture_pending(&mut first.world);
    assert_eq!(
        script(&mut first.world, || acacia_animation_checkpoint_status(id)),
        StatusCode::Ok
    );
    assert_eq!(Arc::strong_count(&pin), 3);

    first.world.get_component_mut::<RigState>(entity).unwrap().speed = 8.0;
    assert_eq!(
        script(&mut first.world, || acacia_animation_checkpoint_restore(id)),
        StatusCode::Ok
    );
    restore_pending(&mut first.world);
    assert_eq!(first.world.get_component::<RigState>(entity).unwrap().speed, 2.0);

    assert_eq!(acacia_animation_checkpoint_release(id), StatusCode::Ok);
    assert_eq!(Arc::strong_count(&pin), 2);
    let reissued = issue_domain(&first.world, entity, TEST_DOMAIN).expect("reissue");
    assert_ne!(id, reissued);
    script(&mut first.world, || {
        assert_eq!(acacia_animation_checkpoint_status(id), StatusCode::InvalidArgument);
    });

    drop(first);
    assert_eq!(Arc::strong_count(&pin), 1);
    assert!(!is_live_handle(reissued));
    assert_eq!(acacia_animation_checkpoint_release(second_id), StatusCode::Ok);
}
