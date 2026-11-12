#![forbid(unsafe_code)]

use std::sync::Mutex;

use acacia_script_rs::{Awake, OnDestroy, ScriptCtx, Update, script};

const TRACE_ATTACH: u8 = 1;
const TRACE_UPDATE_1: u8 = 2;
const TRACE_UPDATE_2: u8 = 3;
const TRACE_DESTROY: u8 = 4;
const TRACE_UNEXPECTED_UPDATE: u8 = u8::MAX;

static TRACE: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[script]
#[derive(Clone, Default)]
pub struct LifecycleProbe {
    updates: u32,
}

impl Awake for LifecycleProbe {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        record(TRACE_ATTACH);
    }
}

impl Update for LifecycleProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.updates += 1;
        let event = match self.updates {
            1 => TRACE_UPDATE_1,
            2 => {
                cx.destroy(cx.entity());
                TRACE_UPDATE_2
            }
            _ => TRACE_UNEXPECTED_UPDATE,
        };
        record(event);
    }
}

impl OnDestroy for LifecycleProbe {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        record(TRACE_DESTROY);
    }
}

fn record(event: u8) {
    TRACE
        .lock()
        .expect("native-script probe trace lock must remain usable")
        .push(event);
}

pub fn reset() {
    TRACE
        .lock()
        .expect("native-script probe trace lock must remain usable")
        .clear();
}

pub fn trace_len() -> usize {
    TRACE
        .lock()
        .expect("native-script probe trace lock must remain usable")
        .len()
}

pub fn trace_event(index: usize) -> u8 {
    TRACE
        .lock()
        .expect("native-script probe trace lock must remain usable")
        .get(index)
        .copied()
        .unwrap_or_default()
}
