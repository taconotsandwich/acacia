use acacia::script::{ScriptCtx, Update, script};
use acacia::test_harness::ScriptHarness;

/// Counts the frames the harness runs it for.
#[script]
#[derive(Default, Clone)]
struct Ticker {
    frames: u32,
}

impl Update for Ticker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.frames += 1;
    }
}

fn main() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.attach(node, Ticker::default());
    harness.update();
    harness.update();
    let frames = harness.script::<Ticker, _>(node, |ticker, _| ticker.frames);
    println!("acacia-rust-facade-test-harness-ok {frames}");
}
