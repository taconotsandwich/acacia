use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_dylib::export_plugin;
use acacia_script_rs::script::{script, ScriptCtx, Update};

static SURVIVOR_COUNT: AtomicUsize = AtomicUsize::new(0);

#[script(execution_order(-10))]
#[derive(Default, Clone)]
struct Panicker;

impl Update for Panicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        panic!("intentional script-fault-plugin Update panic");
    }
}

#[script(execution_order(10))]
#[derive(Default, Clone)]
struct Survivor;

impl Update for Survivor {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        SURVIVOR_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn script_fault_plugin_survivor_count() -> usize {
    SURVIVOR_COUNT.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub extern "C" fn script_fault_plugin_reset() {
    SURVIVOR_COUNT.store(0, Ordering::SeqCst);
}

export_plugin! {
    name: "script_fault_plugin",
    version: "0.1.0",
    exports: [script_fault_plugin_survivor_count, script_fault_plugin_reset],
}
