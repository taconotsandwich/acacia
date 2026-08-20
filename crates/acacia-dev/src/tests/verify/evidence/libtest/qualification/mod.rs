
use super::require_passed_statuses;

#[test]
fn renamed_required_test_suggests_its_original_name() {
    let discovered = ["module::original_behavior", "completely_different", "z"];
    let error = require_passed_statuses("module::renamed_behavior", &[], discovered.into_iter())
        .expect_err("renamed required test should be missing");
    let message = error.to_string();

    assert!(
        message.contains("nearest discovered names: `module::original_behavior`"),
        "unexpected diagnostic: {error}"
    );
}
