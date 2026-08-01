use std::collections::BTreeSet;

use super::super::{options::filter_steps, schedule::validate_catalog_schedule, step::Step};

pub(super) fn select_steps(
    catalog_steps: &[Step],
    only: &[String],
    skip: &[String],
) -> Result<Vec<Step>, String> {
    validate_steps(catalog_steps)?;
    filter_steps(catalog_steps.to_vec(), only, skip)
}

fn validate_steps(steps: &[Step]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for step in steps {
        if !ids.insert(step.id.as_str()) {
            return Err(format!("duplicate verifier step ID `{}`", step.id.as_str()));
        }
        if let Some(reason) = step.configuration_error() {
            return Err(format!("{} ({}): {reason}", step.name, step.id.as_str()));
        }
    }
    validate_catalog_schedule(steps)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_cannot_hide_an_invalid_catalog_step() {
        let visible = Step::command(
            "visible.format",
            "visible format",
            "cargo",
            vec!["fmt", "--check"],
        );
        let hidden = Step::command(
            "hidden.test",
            "hidden test",
            "cargo",
            vec!["test", "-p", "fixture"],
        );

        let error = select_steps(&[visible, hidden], &["visible".to_string()], &[]).unwrap_err();

        assert!(error.contains("test commands cannot use maintenance-command evidence"));
    }
}
