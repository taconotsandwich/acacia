use super::*;

#[test]
fn scenario_without_requirement_tag_is_rejected() {
    assert!(
        without_tag("@requirement:runtime.play-mode.snapshot")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing requirement ID tag"))
    );
}

#[test]
fn scenario_without_criticality_tag_is_rejected() {
    assert!(
        without_tag("@criticality:required")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing requirement criticality tag"))
    );
}

#[test]
fn scenario_without_oracle_tag_is_rejected() {
    assert!(
        without_tag("@oracle:state-transition")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing oracle class tag"))
    );
}

#[test]
fn scenario_without_oracle_independence_tag_is_rejected() {
    assert!(
        without_tag("@independence:independently-derived")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing oracle independence tag"))
    );
}

#[test]
fn scenario_without_environment_tag_is_rejected() {
    assert!(
        without_tag("@environment:headless")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing environment tag"))
    );
}

#[test]
fn scenario_without_automation_tag_is_rejected() {
    assert!(
        without_tag("@automation:automated")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing automation tag"))
    );
}

#[test]
fn scenario_without_clock_control_is_rejected() {
    assert!(
        without_tag("@timestep:1/60")
            .violations()
            .iter()
            .any(|violation| violation.contains("declare exactly one clock control"))
    );
}

#[test]
fn scenario_without_randomness_control_is_rejected() {
    assert!(
        without_tag("@randomness:none")
            .violations()
            .iter()
            .any(|violation| violation.contains("declare exactly one randomness control"))
    );
}
