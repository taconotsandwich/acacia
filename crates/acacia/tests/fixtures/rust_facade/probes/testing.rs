use acacia::core::SettingOverride;
use acacia::script::{ScriptCtx, Update, script};
use acacia::testing::{ScriptHarness, ScriptTest, TestContext, TestFailure, TestStep, acacia_test};
use acacia::zones::{ZoneOverride, ZoneResolveMode};

/// An override type a game declares through the facade's zone module.
#[derive(Default, Clone, ZoneOverride)]
#[zone_override(type_name = "probe.Rain", resolve_mode = Normalized)]
struct Rain {
    #[zone_field(blend = Lerp)]
    rate: SettingOverride<f32>,
}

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

/// A case `acacia test` runs in a host; the probe checks it registers.
#[acacia_test(max_frames = 2, tags = ["probe"])]
#[derive(Default)]
struct TickerCase;

impl ScriptTest for TickerCase {
    fn resume(&mut self, _cx: &mut ScriptCtx<'_>, _test: &mut TestContext) -> Result<TestStep, TestFailure> {
        Ok(TestStep::Complete)
    }
}

fn main() {
    assert_eq!(Rain::schema().type_name, "probe.Rain");
    assert_eq!(Rain::resolve_mode(), ZoneResolveMode::Normalized);
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.attach(node, Ticker::default());
    harness.update();
    harness.update();
    let frames = harness.script::<Ticker, _>(node, |ticker, _| ticker.frames);
    let cases = acacia::__private::testing::TEST_REGISTRATIONS.len();
    println!("acacia-rust-facade-testing-ok {frames} {cases}");
}
