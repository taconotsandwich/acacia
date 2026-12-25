use std::sync::Arc;

use acacia_app::{App, MinimalPlugins};
use acacia_core::Entity;
use acacia_ecs::{Component, FrameExecution, Phase, World};

use crate::checkpoints::{AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints, CapturedCheckpoint};
use crate::engine::checkpoints::{capture_pending, install, register_domain, request_domain, restore_pending};

const TEST_DOMAIN: u64 = u64::from_be_bytes(*b"TESTCKPT");

#[derive(Clone)]
struct Counter {
    speed: f32,
    pin: Arc<()>,
}

impl Component for Counter {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Counter"
    }
}

struct CapturedCounter {
    entity: Entity,
    speed: f32,
    _pin: Arc<()>,
}

impl CapturedCheckpoint for CapturedCounter {
    fn restore(&mut self, world: &mut World) -> Result<(), String> {
        if !world.is_alive(self.entity) {
            return Err("entity is dead".into());
        }
        let mut counter = world
            .get_component_mut::<Counter>(self.entity)
            .ok_or_else(|| "counter was removed".to_owned())?;
        counter.speed = self.speed;
        Ok(())
    }
}

fn capture_counter(world: &World, entity: Entity) -> Result<Box<dyn CapturedCheckpoint>, String> {
    let counter = world
        .get_component::<Counter>(entity)
        .ok_or_else(|| "counter was removed".to_owned())?;
    Ok(Box::new(CapturedCounter {
        entity,
        speed: counter.speed,
        _pin: Arc::clone(&counter.pin),
    }))
}

fn checkpoint_scene() -> (App, Entity, Arc<()>) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.world.register_component::<Counter>("Counter");
    register_domain(&mut app.world, TEST_DOMAIN, capture_counter);
    install(&mut app);
    install(&mut app);
    let pin = Arc::new(());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Counter {
            speed: 1.0,
            pin: Arc::clone(&pin),
        },
    );
    (app, entity, pin)
}

fn request(app: &App, entity: Entity) -> AnimationCheckpoint {
    request_domain(&app.world.resource::<AnimationCheckpoints>(), entity, TEST_DOMAIN)
}

#[test]
fn checkpoint_captures_at_update_end_and_restores_before_next_update() {
    let (mut app, entity, _) = checkpoint_scene();
    app.add_exclusive_system_to_set(Phase::LateUpdate, "acacia::managed::late::finish", move |world| {
        world.get_component_mut::<Counter>(entity).unwrap().speed = 2.0;
    });
    let checkpoint = request(&app, entity);
    assert_eq!(checkpoint.is_ready(), Ok(false));
    assert_eq!(checkpoint.request_restore(), Err(AnimationCheckpointError::Pending));

    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert_eq!(checkpoint.is_ready(), Ok(false));

    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    app.world.get_component_mut::<Counter>(entity).unwrap().speed = 9.0;
    assert_eq!(checkpoint.request_restore(), Ok(()));
    assert_eq!(checkpoint.is_ready(), Ok(false));
    restore_pending(&mut app.world);

    assert_eq!(checkpoint.is_ready(), Ok(true));
    assert_eq!(app.world.get_component::<Counter>(entity).unwrap().speed, 2.0);
}

#[test]
fn rejected_capture_and_restore_report_reasons_and_release_pins_on_drop() {
    let (mut app, entity, pin) = checkpoint_scene();
    app.world.remove::<Counter>(entity);
    let failed = request(&app, entity);
    capture_pending(&mut app.world);
    let rejected = failed.is_ready().unwrap_err();
    assert!(matches!(rejected, AnimationCheckpointError::CaptureRejected(_)));
    assert_eq!(failed.request_restore(), Err(rejected));

    app.world.insert(
        entity,
        Counter {
            speed: 3.0,
            pin: Arc::clone(&pin),
        },
    );
    let released = request(&app, entity);
    let kept = request(&app, entity);
    capture_pending(&mut app.world);
    assert_eq!(Arc::strong_count(&pin), 4);

    drop(released);
    assert_eq!(Arc::strong_count(&pin), 3);

    app.world.despawn(entity);
    assert_eq!(kept.request_restore(), Ok(()));
    restore_pending(&mut app.world);
    let restore_err = kept.is_ready().unwrap_err();
    assert!(matches!(restore_err, AnimationCheckpointError::RestoreRejected(_)));
    assert_eq!(kept.request_restore(), Ok(()));

    drop(app);
    assert_eq!(Arc::strong_count(&pin), 1);
    assert_eq!(kept.is_ready(), Err(AnimationCheckpointError::WorldDropped));
    assert_eq!(kept.request_restore(), Err(AnimationCheckpointError::WorldDropped));
}
