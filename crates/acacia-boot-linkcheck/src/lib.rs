#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};

use acacia_boot::AppExit;
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};

static UPDATE_COUNT: AtomicU32 = AtomicU32::new(0);

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
pub struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
}

impl Update for Ticker {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        self.ticks = self.ticks.saturating_add(1);
        UPDATE_COUNT.fetch_add(1, Ordering::Relaxed);
        if self.ticks >= self.limit {
            ctx.resource::<AppExit>()
                .expect("AppExit should be exposed by the boot host")
                .request_with_code(0);
        }
    }
}

export_scripts!();
