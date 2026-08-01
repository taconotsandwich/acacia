use std::{any::Any, collections::BTreeSet, thread};

use super::super::schedule::StepSchedule;

pub(crate) struct WaveScheduler<'a> {
    schedules: &'a [StepSchedule],
    completed: Vec<bool>,
    remaining: usize,
    width: usize,
}

impl<'a> WaveScheduler<'a> {
    pub(crate) fn new(schedules: &'a [StepSchedule], width: usize) -> Result<Self, String> {
        if width == 0 {
            return Err("verifier schedule width must be positive".to_string());
        }
        Ok(Self {
            schedules,
            completed: vec![false; schedules.len()],
            remaining: schedules.len(),
            width,
        })
    }

    pub(crate) fn next_wave(&self) -> Result<Option<Vec<usize>>, String> {
        if self.remaining == 0 {
            return Ok(None);
        }

        let mut resources = BTreeSet::new();
        let mut wave = Vec::new();
        for (index, schedule) in self.schedules.iter().enumerate() {
            if self.completed[index]
                || !schedule
                    .dependencies
                    .iter()
                    .all(|dependency| self.completed.get(*dependency) == Some(&true))
                || schedule
                    .exclusive_resources
                    .iter()
                    .any(|resource| resources.contains(resource))
            {
                continue;
            }
            resources.extend(schedule.exclusive_resources.iter().copied());
            wave.push(index);
            if wave.len() == self.width {
                break;
            }
        }

        if wave.is_empty() {
            return Err("verifier schedule cannot make progress".to_string());
        }
        Ok(Some(wave))
    }

    pub(crate) fn complete(&mut self, wave: &[usize]) -> Result<(), String> {
        for index in wave {
            let Some(completed) = self.completed.get_mut(*index) else {
                return Err(format!(
                    "verifier schedule completed unknown step index {index}"
                ));
            };
            if *completed {
                return Err(format!(
                    "verifier schedule completed step index {index} twice"
                ));
            }
            *completed = true;
            self.remaining -= 1;
        }
        Ok(())
    }
}

pub(crate) fn execute_wave<T, F>(wave: &[usize], execute: F) -> Vec<(usize, Result<T, String>)>
where
    T: Send,
    F: Fn(usize) -> Result<T, String> + Sync,
{
    let mut outcomes = thread::scope(|scope| {
        let mut workers = Vec::with_capacity(wave.len());
        for index in wave.iter().copied() {
            let execute = &execute;
            workers.push((index, scope.spawn(move || execute(index))));
        }
        workers
            .into_iter()
            .map(|(index, worker)| {
                let outcome = worker.join().unwrap_or_else(|panic| {
                    Err(format!(
                        "verifier step worker {index} panicked: {}",
                        panic_detail(panic)
                    ))
                });
                (index, outcome)
            })
            .collect::<Vec<_>>()
    });
    outcomes.sort_by_key(|(index, _)| *index);
    outcomes
}

fn panic_detail(panic: Box<dyn Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread::ThreadId,
        time::Duration,
    };

    use super::*;
    use crate::verify::{StepOutcome, StepReport, StepResource};

    fn schedule(dependencies: &[usize], resources: &[StepResource]) -> StepSchedule {
        StepSchedule {
            dependencies: dependencies.to_vec(),
            exclusive_resources: resources.to_vec(),
        }
    }

    fn report(name: &str) -> StepReport {
        StepReport {
            id: format!("fixture.{name}"),
            name: name.to_string(),
            command: vec!["true".to_string()],
            evidence_policy: "maintenance-command".to_string(),
            evidence: None,
            duration: Duration::ZERO,
            outcome: StepOutcome::Passed,
            stdout_log: None,
            stderr_log: None,
        }
    }

    #[test]
    fn waves_are_catalog_ordered_and_wait_for_dependencies() {
        let schedules = [
            schedule(&[], &[]),
            schedule(&[0], &[]),
            schedule(&[], &[]),
            schedule(&[1], &[]),
        ];
        let mut scheduler = WaveScheduler::new(&schedules, 2).unwrap();

        let first = scheduler.next_wave().unwrap().unwrap();
        assert_eq!(first, vec![0, 2]);
        scheduler.complete(&first).unwrap();
        let second = scheduler.next_wave().unwrap().unwrap();
        assert_eq!(second, vec![1]);
        scheduler.complete(&second).unwrap();
        let third = scheduler.next_wave().unwrap().unwrap();
        assert_eq!(third, vec![3]);
        scheduler.complete(&third).unwrap();
        assert_eq!(scheduler.next_wave().unwrap(), None);
    }

    #[test]
    fn a_wave_skips_conflicting_resources_but_keeps_scanning() {
        let schedules = [
            schedule(&[], &[StepResource::GpuAdapter]),
            schedule(&[], &[StepResource::GpuAdapter]),
            schedule(&[], &[]),
        ];
        let mut scheduler = WaveScheduler::new(&schedules, 2).unwrap();

        let first = scheduler.next_wave().unwrap().unwrap();
        assert_eq!(first, vec![0, 2]);
        scheduler.complete(&first).unwrap();
        assert_eq!(scheduler.next_wave().unwrap().unwrap(), vec![1]);
    }

    #[test]
    fn invalid_width_and_dependencies_return_errors() {
        let schedules = [schedule(&[], &[]), schedule(&[], &[])];
        assert!(WaveScheduler::new(&schedules, 0).is_err());

        let cyclic = [schedule(&[0], &[])];
        let scheduler = WaveScheduler::new(&cyclic, 1).unwrap();
        assert_eq!(
            scheduler.next_wave().unwrap_err(),
            "verifier schedule cannot make progress"
        );
    }

    #[test]
    fn wave_execution_uses_workers_and_returns_catalog_order() {
        let coordinator = thread::current().id();
        let reports = execute_wave(&[2, 0, 1], |_| Ok(thread::current().id()))
            .into_iter()
            .map(|(index, report)| (index, report.unwrap()))
            .collect::<Vec<_>>();

        assert_eq!(
            reports.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert!(reports
            .iter()
            .all(|(_, worker): &(usize, ThreadId)| *worker != coordinator));
    }

    #[test]
    fn wave_execution_returns_the_lowest_catalog_error_after_joining() {
        let outcomes = execute_wave(&[2, 1], |index| -> Result<(), String> {
            Err(format!("error-{index}"))
        });

        assert_eq!(outcomes[0], (1, Err("error-1".to_string())));
        assert_eq!(outcomes[1], (2, Err("error-2".to_string())));
    }

    #[test]
    fn wave_execution_joins_siblings_after_a_worker_panics() {
        let sibling_completed = Arc::new(AtomicBool::new(false));
        let outcomes = execute_wave(&[0, 1], {
            let sibling_completed = Arc::clone(&sibling_completed);
            move |index| {
                if index == 0 {
                    panic!("fixture panic");
                }
                sibling_completed.store(true, Ordering::SeqCst);
                Ok(())
            }
        });

        assert!(sibling_completed.load(Ordering::SeqCst));
        assert!(outcomes[0]
            .1
            .as_ref()
            .unwrap_err()
            .contains("fixture panic"));
        assert!(outcomes[1].1.is_ok());
    }

    #[test]
    fn report_output_waits_for_gaps_and_remains_catalog_ordered() {
        let mut reports = vec![(0, report("zero")), (2, report("two"))];
        let mut output = Vec::new();
        let mut next = 0;

        super::super::write_indexed_reports(&mut output, &reports, 3, &mut next, true).unwrap();
        assert_eq!(
            String::from_utf8(output.clone()).unwrap().lines().count(),
            1
        );

        reports.push((1, report("one")));
        reports.sort_by_key(|(index, _)| *index);
        super::super::write_indexed_reports(&mut output, &reports, 3, &mut next, true).unwrap();

        let output = String::from_utf8(output).unwrap();
        assert!(output.find("zero").unwrap() < output.find("one").unwrap());
        assert!(output.find("one").unwrap() < output.find("two").unwrap());
    }
}
