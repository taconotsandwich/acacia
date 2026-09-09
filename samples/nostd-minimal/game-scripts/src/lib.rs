#![cfg_attr(not(feature = "std"), no_std)]

use acacia_boot::AppExit;
use acacia_script_rs::{script, ScriptCtx, Start, Update};

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
}

impl Update for Ticker {
    fn update(&mut self, _ctx: &mut ScriptCtx) {
        self.ticks = self.ticks.saturating_add(1);
    }
}

impl Start for Ticker {
    fn start(&mut self, ctx: &mut ScriptCtx) {
        ctx.spawn_coroutine(|co| async move {
            co.next_frame().await;
            co.with_world(|world| {
                let script = world.get_mut::<Ticker>().unwrap();
                script.ticks = script.ticks.saturating_add(1);
            })
            .await;
            co.next_frame().await;
            co.until(|world| {
                let script = world.get::<Ticker>().unwrap();
                script.ticks >= script.limit
            })
            .await;
            co.with_world(|world| {
                world
                    .resource::<AppExit>()
                    .expect("AppExit should be exposed by the boot host")
                    .request_with_code(0);
            })
            .await;
        });
    }
}
