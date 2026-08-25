#![cfg_attr(not(feature = "std"), no_std)]

use acacia_boot::AppExit;
use acacia_dylib::export_lib;
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};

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

export_scripts!();

#[no_mangle]
pub extern "C" fn game_scripts_version() -> u32 {
    1
}

export_lib! {
    name: "game-scripts",
    version: "0.1.0",
    exports: [game_scripts_version],
}
