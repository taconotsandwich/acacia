#![no_std]
use acacia_boot::AppExit;
use acacia_script_rs::script::{
    Behavior, BehaviorInput, BehaviorStep, ProjectSettings, ScriptCtx, Start, Update, data, project_settings, script,
};
use core::sync::atomic::{AtomicU32, Ordering};
static UPDATE_COUNT: AtomicU32 = AtomicU32::new(0);
pub const BEHAVIOR_EXIT_CODE: i32 = 23;
#[data]
#[project_settings("linkcheck_settings")]
#[derive(Debug, PartialEq)]
pub struct LinkcheckSettings {
    #[field]
    pub exit_code: i32,
}
impl Default for LinkcheckSettings {
    fn default() -> Self {
        Self {
            exit_code: BEHAVIOR_EXIT_CODE,
        }
    }
}
#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
pub struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
    behavior_stage: u32,
    waited_frames: u32,
}
impl Start for Ticker {
    fn start(&mut self, ctx: &mut ScriptCtx) {
        ctx.start_behavior();
    }
}
impl Behavior for Ticker {
    fn resume(&mut self, ctx: &mut ScriptCtx<'_>, _: BehaviorInput) -> BehaviorStep {
        match self.behavior_stage {
            0 if self.waited_frames < self.limit => {
                self.waited_frames += 1;
                BehaviorStep::next_frame()
            }
            0 => {
                assert!(self.ticks >= self.limit);
                self.behavior_stage = 1;
                BehaviorStep::seconds(0.032)
            }
            1 => {
                self.behavior_stage = 2;
                BehaviorStep::end_of_frame()
            }
            2 => {
                let code = ProjectSettings::get::<LinkcheckSettings>(ctx)
                    .expect("linkcheck settings should decode")
                    .exit_code;
                ctx.resource::<AppExit>()
                    .expect("AppExit should be exposed by the boot host")
                    .request_with_code(code);
                BehaviorStep::Complete
            }
            _ => unreachable!(),
        }
    }
}
impl Update for Ticker {
    fn update(&mut self, _: &mut ScriptCtx) {
        self.ticks = self.ticks.saturating_add(1);
        UPDATE_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}
