#![cfg_attr(not(feature = "std"), no_std)]
use acacia_boot::AppExit;
use acacia_script_rs::script::{script, Behavior, BehaviorInput, BehaviorStep, ScriptCtx, Start, Update};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
    stage: u32,
}
impl Update for Ticker {
    fn update(&mut self, _: &mut ScriptCtx) { self.ticks = self.ticks.saturating_add(1); }
}
impl Start for Ticker {
    fn start(&mut self, ctx: &mut ScriptCtx) { ctx.start_behavior(); }
}
impl Behavior for Ticker {
    fn resume(&mut self, ctx: &mut ScriptCtx<'_>, _: BehaviorInput) -> BehaviorStep {
        match self.stage {
            0 => { self.stage = 1; BehaviorStep::next_frame() }
            1 => {
                self.ticks = self.ticks.saturating_add(1);
                self.stage = 2;
                BehaviorStep::next_frame()
            }
            _ if self.ticks < self.limit => BehaviorStep::next_frame(),
            _ => {
                ctx.resource::<AppExit>().expect("AppExit should be exposed by the boot host").request_with_code(0);
                BehaviorStep::Complete
            }
        }
    }
}
