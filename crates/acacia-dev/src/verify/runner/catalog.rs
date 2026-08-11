use std::collections::BTreeSet;

use super::super::{options::filter_steps, schedule::validate_catalog_schedule, step::Step};

pub(super) fn select_steps(
    catalog_steps: &[Step],
    only: &[String],
    skip: &[String],
) -> Result<Vec<Step>, String> {
    validate_steps(catalog_steps)?;
    let selected = filter_steps(catalog_steps.to_vec(), only, skip)?;
    require_declared_predecessors(&selected)?;
    Ok(selected)
}

/// The catalog is checked whole, so a broken `.after()` edge can only come from
/// the operator's own filter. Running a step without the predecessor it declared
/// produces a red that describes the missing fixture rather than the step under
/// test, which is the opposite of what the filter was reached for.
fn require_declared_predecessors(steps: &[Step]) -> Result<(), String> {
    let selected = steps
        .iter()
        .map(|step| step.id.as_str())
        .collect::<BTreeSet<_>>();
    let dropped = steps
        .iter()
        .flat_map(|step| {
            step.dependencies
                .iter()
                .copied()
                .filter(|dependency| !selected.contains(dependency))
                .map(|dependency| (step.id.as_str(), dependency))
        })
        .collect::<BTreeSet<_>>();
    if dropped.is_empty() {
        return Ok(());
    }
    let edges = dropped
        .iter()
        .map(|(step, dependency)| format!("`{step}` runs after `{dependency}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let includes = dropped
        .iter()
        .map(|(_, dependency)| format!("--only={dependency}"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(" ");
    Err(format!(
        "this selection excludes steps that selected steps declared they run after: {edges}; add {includes} or widen the filter"
    ))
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

    fn ordered_pair() -> [Step; 2] {
        [
            Step::command("fixture.producer", "producer", "true", vec![]),
            Step::command("fixture.consumer", "consumer", "true", vec![]).after("fixture.producer"),
        ]
    }

    #[test]
    fn filtering_out_a_declared_predecessor_names_it_instead_of_running_without_it() {
        let error =
            select_steps(&ordered_pair(), &["fixture.consumer".to_string()], &[]).unwrap_err();

        assert!(error.contains("fixture.consumer"), "{error}");
        assert!(error.contains("fixture.producer"), "{error}");
        assert!(error.contains("--only=fixture.producer"), "{error}");
    }

    #[test]
    fn skipping_a_declared_predecessor_is_refused_the_same_way() {
        let error =
            select_steps(&ordered_pair(), &[], &["fixture.producer".to_string()]).unwrap_err();

        assert!(error.contains("fixture.producer"), "{error}");
    }

    #[test]
    fn a_selection_keeping_both_ends_of_an_edge_is_accepted() {
        let selected = select_steps(&ordered_pair(), &["fixture.".to_string()], &[]).unwrap();

        assert_eq!(selected.len(), 2);
    }

    /// Dropping the consumer leaves the producer with nothing pointing at it, so
    /// the guard must not read an edge backwards and refuse a narrower run.
    #[test]
    fn filtering_out_a_dependent_leaves_its_predecessor_selectable() {
        let selected =
            select_steps(&ordered_pair(), &["fixture.producer".to_string()], &[]).unwrap();

        assert_eq!(selected.len(), 1);
    }
}
