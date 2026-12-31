use acacia::core::SettingOverride;
use acacia::script::{ScriptCtx, Update, script};
use acacia::testing::{
    ScriptHarness, ScriptTest, TestContext, TestFailure, TestInstance, TestInstanceRole, TestInstanceSpec, TestStep,
    acacia_test,
};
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
#[acacia_test(max_frames = 2, max_instances = 1, tags = ["probe"])]
#[derive(Default)]
struct TickerCase {
    server: Option<TestInstance>,
}

impl ScriptTest for TickerCase {
    fn resume(&mut self, _cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        match &self.server {
            None => {
                let server = self.server.insert(test.spawn_instance(TestInstanceSpec::server("server"))?);
                Ok(server.wait_launch_value("net.bound.quic", std::time::Duration::from_secs(5)))
            }
            Some(server) => Ok(server.stop()),
        }
    }
}

fn main() {
    assert_eq!(Rain::schema().type_name, "probe.Rain");
    assert_eq!(Rain::resolve_mode(), ZoneResolveMode::Normalized);
    assert_eq!(TestInstanceSpec::client("client").role, TestInstanceRole::Client);
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.attach(node, Ticker::default());
    harness.update();
    harness.update();
    let frames = harness.script::<Ticker, _>(node, |ticker, _| ticker.frames);
    let cases = acacia::__private::testing::TEST_REGISTRATIONS.len();
    println!("acacia-rust-facade-testing-ok {frames} {cases}");
}
