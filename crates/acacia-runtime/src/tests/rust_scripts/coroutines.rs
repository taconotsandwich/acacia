use std::time::Duration;

use acacia_app::{AppExit, MinimalPlugins, Time};
use acacia_ecs::{Component, WorldAccess};
use acacia_script_rs::{script, CoroutineHandle, CoroutineStatus, ScriptCtx, ScriptSeams, Start};
use acacia_scripting_core::PendingScriptFields;

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct CoroutineActor {
    stage: u32,
    handle: Option<CoroutineHandle>,
}

impl Start for CoroutineActor {
    fn start(&mut self, context: &mut ScriptCtx) {
        self.handle = Some(context.spawn_coroutine(|co| async move {
            co.next_frame().await;
            co.with_world(|world| world.get_mut::<Self>().unwrap().stage = 1)
                .await;
            co.seconds(0.25).await;
            co.with_world(|world| world.get_mut::<Self>().unwrap().stage = 2)
                .await;
            co.end_of_frame().await;
            co.with_world(|world| {
                world.get_mut::<Self>().unwrap().stage = 3;
                world.resource::<AppExit>().unwrap().request_with_code(23);
            })
            .await;
        }));
    }
}

#[test]
fn hosted_play_runs_wait_mutate_wait_and_end_of_frame_through_installed_systems() {
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    let exit = app.world.resource::<AppExit>().clone();
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, CoroutineActor::name(), &[]);
    run_native_boot_attach(&mut app).unwrap();
    let seams = ScriptSeams::default();
    for expected in [0, 1, 1, 3] {
        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_millis(125));
        app.run_once();
        let context = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&app.world),
            &seams,
        );
        let actor = context.get::<CoroutineActor>().unwrap();
        assert_eq!(actor.stage, expected);
        assert_eq!(
            exit.exit_code(),
            if expected == 3 { Some(23) } else { None }
        );
        let status = actor.handle.as_ref().unwrap().status();
        assert_eq!(
            status,
            if expected == 3 {
                CoroutineStatus::Completed
            } else {
                CoroutineStatus::Running
            }
        );
    }
    app.world.despawn(entity);
}
