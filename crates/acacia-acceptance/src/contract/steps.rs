use cucumber::gherkin::{Scenario, StepType};

pub(super) fn validate_scenario_step_phases(
    scenario: &Scenario,
    location: &str,
    violations: &mut Vec<String>,
) {
    if scenario.steps.is_empty() {
        violations.push(format!("{location}: scenario has no executable steps"));
        return;
    }

    for (step_type, label) in [
        (StepType::Given, "Given setup"),
        (StepType::When, "When action"),
        (StepType::Then, "Then assertion"),
    ] {
        if !scenario.steps.iter().any(|step| step.ty == step_type) {
            violations.push(format!("{location}: scenario has no {label}"));
        }
    }

    let mut prior: Option<u8> = None;
    for step in &scenario.steps {
        let rank = match step.ty {
            StepType::Given => 0_u8,
            StepType::When => 1,
            StepType::Then => 2,
        };
        if prior.is_some_and(|prior_rank| rank < prior_rank) {
            violations.push(format!(
                "{location}: {:?} step `{}` at source line {} regresses the \
                 Given/When/Then phase order",
                step.ty, step.value, step.position.line
            ));
        }
        prior = Some(prior.map_or(rank, |prior_rank| prior_rank.max(rank)));
    }
}
