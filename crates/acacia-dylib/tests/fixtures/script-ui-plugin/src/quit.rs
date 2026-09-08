use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_app::AppExit;
use acacia_script_rs::{script, OnApplicationQuit, ScriptCtx, Update};

static QUIT_COUNT: AtomicUsize = AtomicUsize::new(0);

#[script(access(resource_read(AppExit)))]
#[derive(Default, Clone)]
struct ExitDriver;

impl Update for ExitDriver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        cx.resource::<AppExit>().unwrap().request_with_code(7);
    }
}

impl OnApplicationQuit for ExitDriver {
    fn on_application_quit(&mut self, cx: &mut ScriptCtx) {
        assert_eq!(cx.resource::<AppExit>().unwrap().exit_code(), Some(7));
        QUIT_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn script_ui_plugin_quit_count() -> usize {
    QUIT_COUNT.load(Ordering::SeqCst)
}

pub(crate) fn reset() {
    QUIT_COUNT.store(0, Ordering::SeqCst);
}
