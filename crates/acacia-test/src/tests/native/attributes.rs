use super::*;
use crate::{acacia_test, after_each, before_each};
use std::sync::atomic::{AtomicUsize, Ordering};

static CONSTRUCTED: AtomicUsize = AtomicUsize::new(0);
const STEPS: u32 = 3;
const PLAN: &str = "duel";

#[acacia_test(fixture = "world.acacia", plan = PLAN, instance = "client", tags = ["native"], max_frames = 8)]
#[test_case("constant", steps = STEPS)]
#[test_case("literal", steps = 2)]
#[covers("node.name")]
struct AttributedCase {
    steps: u32,
}
impl Default for AttributedCase {
    fn default() -> Self {
        CONSTRUCTED.fetch_add(1, Ordering::Relaxed);
        Self { steps: 0 }
    }
}
impl ScriptTest for AttributedCase {
    #[before_each]
    fn prepare(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.observe("steps", self.steps)
    }
    fn resume(&mut self, _: &mut ScriptCtx<'_>, _: &mut TestContext) -> Result<TestStep, TestFailure> {
        Ok(TestStep::Complete)
    }
    #[after_each]
    fn clean(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.observe("finished", true)
    }
}

#[test]
fn authored_attributes_discover_static_parameters_then_construct_the_selected_case() {
    let descriptors = discover().unwrap();
    let selected = descriptors
        .iter()
        .find(|test| test.name == "AttributedCase[constant]")
        .unwrap();
    assert_eq!(CONSTRUCTED.load(Ordering::Relaxed), 0);
    assert_eq!(selected.parameters, vec![serde_json::json!({"steps": 3})]);
    assert_eq!(selected.options.fixture, "world.acacia");
    assert_eq!(selected.options.plan, "duel");
    assert_eq!(selected.options.instance, "client");
    assert_eq!(selected.covers, ["node.name"]);
    let (mut world, registry, driver) = execution::setup(&selected.id);
    assert_eq!(CONSTRUCTED.load(Ordering::Relaxed), 1);
    acacia_script_host::runners::run_native_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Passed);
    assert_eq!(drain_commands().len(), 2);
    world.despawn(driver);
    clear().unwrap();
}
