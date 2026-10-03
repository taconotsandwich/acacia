use std::collections::BTreeSet;

use super::super::libtest_target;
use crate::cargo_selection::command_selection;
use crate::step_catalog::{validate_breadth_steps, BreadthStep};
use crate::verify::{HostPlatform, Step, StepKind};

pub(super) fn validate(breadth_packages: &BTreeSet<String>, steps: &[Step]) -> Result<(), String> {
    let breadth_steps = steps
        .iter()
        .filter(|step| step.id.as_str().starts_with("breadth."))
        .map(|step| BreadthStep {
            id: step.id.as_str(),
            mac_scoped: step.kind == StepKind::HostRequired(HostPlatform::MacOsAarch64),
            libtest: libtest_target(&step.evidence_policy).is_some(),
            packages: command_selection(&step.args).map(|selection| {
                selection
                    .cargo
                    .packages
                    .iter()
                    .map(|package| (*package).to_owned())
                    .collect()
            }),
        })
        .collect::<Vec<_>>();
    validate_breadth_steps(breadth_packages, &breadth_steps)
}
