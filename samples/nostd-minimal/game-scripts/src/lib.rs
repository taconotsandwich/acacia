#![cfg_attr(not(feature = "std"), no_std)]

use acacia_boot::AppExit;
use acacia_script_rs::{script, ScriptCtx, Update};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
}

impl Update for Ticker {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        self.ticks = self.ticks.saturating_add(1);
        if self.ticks >= self.limit {
            ctx.resource::<AppExit>()
                .expect("AppExit should be exposed by the boot host")
                .request_with_code(0);
        }
    }
}
