use std::path::Path;

use super::{
    BaselineCase, CaseMedian, CriterionMedian, cargo_target_dir, read_current_medians,
    select_medians,
};

#[derive(Debug, PartialEq)]
struct CaseMeasurements {
    id: String,
    measurements: Vec<CriterionMedian>,
}

#[derive(Debug, Default, PartialEq)]
pub(in super::super) struct Measurements {
    cases: Vec<CaseMeasurements>,
    completed_runs: usize,
}

impl Measurements {
    pub(in super::super) fn capture(
        &mut self,
        root: &Path,
        case_ids: &[String],
    ) -> Result<(), String> {
        if case_ids.is_empty() {
            self.completed_runs += 1;
            return Ok(());
        }
        let current = read_current_medians(&cargo_target_dir(root))?;
        for case in select_medians(case_ids, &current)? {
            if let Some(measurements) = self
                .cases
                .iter_mut()
                .find(|measurements| measurements.id == case.id)
            {
                measurements.measurements.push(case.measurement);
            } else {
                self.cases.push(CaseMeasurements {
                    id: case.id,
                    measurements: vec![case.measurement],
                });
            }
        }
        self.completed_runs += 1;
        Ok(())
    }

    pub(super) fn aggregate(&self) -> Result<Vec<CaseMedian>, String> {
        self.cases
            .iter()
            .map(|case| {
                if case.measurements.len() != self.completed_runs {
                    return Err(format!(
                        "benchmark case '{}' produced Criterion results in {} of {} repeats",
                        case.id,
                        case.measurements.len(),
                        self.completed_runs
                    ));
                }
                Ok(CaseMedian {
                    id: case.id.clone(),
                    measurement: aggregate_measurements(&case.id, &case.measurements)?,
                })
            })
            .collect()
    }
}

pub(super) fn aggregate_measurements(
    id: &str,
    measurements: &[CriterionMedian],
) -> Result<BaselineCase, String> {
    let Some(first) = measurements.first().copied() else {
        return Err(format!(
            "benchmark case '{id}' has no captured Criterion measurements"
        ));
    };
    let mut minimum = first;
    let mut maximum_ns = first.median_ns;
    for measurement in &measurements[1..] {
        if measurement.median_ns < minimum.median_ns {
            minimum = *measurement;
        }
        if measurement.median_ns > maximum_ns {
            maximum_ns = measurement.median_ns;
        }
    }
    Ok(BaselineCase {
        median_ns: minimum.median_ns,
        confidence_interval: minimum.confidence_interval,
        spread_pct: (maximum_ns - minimum.median_ns) / minimum.median_ns * 100.0,
        repeat_count: measurements.len(),
    })
}
