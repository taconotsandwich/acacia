use std::time::Duration;

use acacia_app::{AppExit, MinimalPlugins, Time};
use acacia_ecs::{Component, WorldAccess};
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::{behavior::BehaviorHandle, behavior::BehaviorStatus, ctx::ScriptSeams};
use acacia_script_rs::script::{Behavior, BehaviorInput, BehaviorStep, ScriptCtx, Start, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct BehaviorActor {
    stage: u32,
    step: u32,
    handle: Option<BehaviorHandle>,
}

impl Start for BehaviorActor {
    fn start(&mut self, context: &mut ScriptCtx) {
        self.handle = Some(context.start_behavior());
    }
}
impl Behavior for BehaviorActor {
    fn resume(&mut self, context: &mut ScriptCtx<'_>, _: BehaviorInput) -> BehaviorStep {
        let step = self.step;
        self.step += 1;
        match step {
            0 => BehaviorStep::next_frame(),
            1 => {
                self.stage = 1;
                BehaviorStep::seconds(0.25)
            }
            2 => {
                self.stage = 2;
                BehaviorStep::end_of_frame()
            }
            _ => {
                self.stage = 3;
                context.resource::<AppExit>().unwrap().request_with_code(23);
                BehaviorStep::COMPLETE
            }
        }
    }
}

#[test]
fn hosted_play_runs_wait_mutate_wait_and_end_of_frame_through_installed_systems() {
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    let exit = app.world.resource::<AppExit>().clone();
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, BehaviorActor::name(), &[]);
    run_native_boot_attach(&mut app).unwrap();
    let seams = ScriptSeams::default();
    for expected in [0, 1, 1, 3] {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_before_schedule(Duration::from_millis(125));
        app.run_once();
        let context = acacia_script_host::engine::new_script_ctx(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&app.world),
            &seams,
        );
        let actor = context.get::<BehaviorActor>().unwrap();
        assert_eq!(actor.stage, expected);
        assert_eq!(exit.exit_code(), if expected == 3 { Some(23) } else { None });
        let status = actor.handle.as_ref().unwrap().status();
        assert_eq!(
            status,
            if expected == 3 {
                BehaviorStatus::Completed
            } else {
                BehaviorStatus::Running
            }
        );
    }
    app.world.despawn(entity);
}
