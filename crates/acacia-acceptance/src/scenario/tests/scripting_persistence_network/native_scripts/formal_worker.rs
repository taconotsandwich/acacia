use crate::scenario::reviewed_native_scripts::lifecycle_worker;

#[test]
#[ignore = "scenario-owned subprocess worker"]
fn reviewed_native_lifecycle_worker() {
    lifecycle_worker::run_lifecycle_worker()
        .unwrap_or_else(|error| panic!("reviewed native lifecycle worker failed: {error}"));
}
