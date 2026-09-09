#![no_std]

use core::sync::atomic::{AtomicU32, Ordering};

use acacia_boot::AppExit;
use acacia_script_rs::{script, ScriptCtx, Start, Update};

static UPDATE_COUNT: AtomicU32 = AtomicU32::new(0);

pub const COROUTINE_EXIT_CODE: i32 = 23;

#[script(access(resource_read(AppExit)))]
#[derive(Clone, Default)]
pub struct Ticker {
    #[field]
    limit: u32,
    ticks: u32,
    coroutine_stage: u32,
}

impl Start for Ticker {
    fn start(&mut self, ctx: &mut ScriptCtx) {
        let limit = self.limit;
        ctx.spawn_coroutine(move |co| async move {
            for _ in 0..limit {
                co.next_frame().await;
            }
            co.with_world(|world| {
                let script = world.get_mut::<Ticker>().unwrap();
                assert!(script.ticks >= script.limit);
                script.coroutine_stage = 1;
            })
            .await;
            co.seconds(0.032).await;
            co.with_world(|world| {
                let script = world.get_mut::<Ticker>().unwrap();
                assert_eq!(script.coroutine_stage, 1);
                script.coroutine_stage = 2;
            })
            .await;
            co.end_of_frame().await;
            co.with_world(|world| {
                assert_eq!(world.get::<Ticker>().unwrap().coroutine_stage, 2);
                world
                    .resource::<AppExit>()
                    .expect("AppExit should be exposed by the boot host")
                    .request_with_code(COROUTINE_EXIT_CODE);
            })
            .await;
        });
    }
}

impl Update for Ticker {
    fn update(&mut self, _ctx: &mut ScriptCtx) {
        self.ticks = self.ticks.saturating_add(1);
        UPDATE_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}
