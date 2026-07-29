use std::time::{Duration, Instant};

use acacia_validation::ValidationOutcome;
use cucumber::event::Retries;

use super::tests::{
    accumulator_for, execution_id, fixtures, metadata, observe_fixture_step,
    record_successful_teardown, tags, target,
};
use crate::AcceptanceEnvironment;

#[test]
fn first_failure_followed_by_a_passing_retry_cannot_qualify() {
    let scenario_id = "runtime-retry-control-001";
    let mut accumulator = accumulator_for(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        target(AcceptanceEnvironment::Headless),
    )
    .unwrap();

    assert!(accumulator.reject_retry_metadata(Some(Retries {
        current: 0,
        left: 1,
    })));
    assert!(accumulator.reject_retry_metadata(Some(Retries {
        current: 1,
        left: 0,
    })));

    let started = Instant::now();
    accumulator.start_scenario(execution_id(scenario_id), &tags(scenario_id), started);
    observe_fixture_step(&mut accumulator, scenario_id);
    record_successful_teardown(&mut accumulator, scenario_id);
    accumulator.finish_scenario(
        &execution_id(scenario_id),
        started + Duration::from_millis(1),
    );
    accumulator.run_finished = true;
    assert_eq!(
        accumulator
            .completed
            .get(&execution_id(scenario_id))
            .unwrap()
            .outcome,
        ValidationOutcome::Passed
    );

    let error = accumulator
        .finish()
        .expect_err("retry metadata must invalidate a later passing observation");
    assert!(error.to_string().contains("current=0, left=1"));
    assert!(error.to_string().contains("current=1, left=0"));
}
