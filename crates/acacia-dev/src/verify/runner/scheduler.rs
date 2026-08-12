use std::{
    any::Any,
    collections::BTreeSet,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::mpsc,
    thread,
};

use super::super::{schedule::StepSchedule, step::StepResource};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepState {
    Pending,
    Running,
    Completed,
}

struct CompletionScheduler<'a> {
    schedules: &'a [StepSchedule],
    states: Vec<StepState>,
    active_resources: BTreeSet<StepResource>,
    remaining: usize,
    running: usize,
    width: usize,
}

type IndexedOutcome<T> = (usize, Result<T, String>);

impl<'a> CompletionScheduler<'a> {
    fn new(schedules: &'a [StepSchedule], width: usize) -> Result<Self, String> {
        if width == 0 {
            return Err("verifier schedule width must be positive".to_string());
        }
        Ok(Self {
            schedules,
            states: vec![StepState::Pending; schedules.len()],
            active_resources: BTreeSet::new(),
            remaining: schedules.len(),
            running: 0,
            width,
        })
    }

    fn admit(&mut self) -> Result<Vec<usize>, String> {
        let mut admitted = Vec::new();
        for (index, schedule) in self.schedules.iter().enumerate() {
            if self.running == self.width {
                break;
            }
            if self.states[index] != StepState::Pending
                || !schedule
                    .dependencies
                    .iter()
                    .all(|dependency| self.states.get(*dependency) == Some(&StepState::Completed))
                || schedule
                    .exclusive_resources
                    .iter()
                    .any(|resource| self.active_resources.contains(resource))
            {
                continue;
            }
            self.states[index] = StepState::Running;
            self.running += 1;
            self.active_resources
                .extend(schedule.exclusive_resources.iter().copied());
            admitted.push(index);
        }
        if admitted.is_empty() && self.running == 0 && self.remaining > 0 {
            return Err("verifier schedule cannot make progress".to_string());
        }
        Ok(admitted)
    }

    fn complete(&mut self, index: usize) -> Result<(), String> {
        let Some(state) = self.states.get_mut(index) else {
            return Err(format!(
                "verifier schedule completed unknown step index {index}"
            ));
        };
        if *state != StepState::Running {
            return Err(format!(
                "verifier schedule completed step index {index} while it was not running"
            ));
        }
        *state = StepState::Completed;
        self.running -= 1;
        self.remaining -= 1;
        for resource in &self.schedules[index].exclusive_resources {
            self.active_resources.remove(resource);
        }
        Ok(())
    }
}

pub(crate) fn execute_schedule<T, F, C>(
    schedules: &[StepSchedule],
    width: usize,
    execute: F,
    mut on_complete: C,
) -> Result<Vec<IndexedOutcome<T>>, String>
where
    T: Send,
    F: Fn(usize) -> Result<T, String> + Sync,
    C: FnMut(usize, &T) -> Result<bool, String>,
{
    let mut scheduler = CompletionScheduler::new(schedules, width)?;
    let mut outcomes = Vec::new();
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        let spawn = |indices: Vec<usize>| {
            for index in indices {
                let sender = sender.clone();
                let execute = &execute;
                scope.spawn(move || {
                    let outcome =
                        catch_unwind(AssertUnwindSafe(|| execute(index))).unwrap_or_else(|panic| {
                            Err(format!(
                                "verifier step worker {index} panicked: {}",
                                panic_detail(panic)
                            ))
                        });
                    let _ = sender.send((index, outcome));
                });
            }
        };

        spawn(scheduler.admit()?);
        let mut stopped = false;
        while scheduler.running > 0 {
            let (index, outcome) = receiver
                .recv()
                .map_err(|error| format!("receive verifier step completion: {error}"))?;
            scheduler.complete(index)?;
            stopped |= match &outcome {
                Ok(value) => on_complete(index, value)?,
                Err(_) => true,
            };
            outcomes.push((index, outcome));
            if !stopped {
                spawn(scheduler.admit()?);
            }
        }
        Ok::<(), String>(())
    })?;
    outcomes.sort_by_key(|(index, _)| *index);
    Ok(outcomes)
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
        sync::{Arc, Condvar, Mutex},
        thread::ThreadId,
        time::Duration,
    };

    use super::*;
    use crate::verify::{StepOutcome, StepReport};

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
    fn admissions_are_catalog_ordered_and_wait_for_dependencies() {
        let schedules = [
            schedule(&[], &[]),
            schedule(&[0], &[]),
            schedule(&[], &[]),
            schedule(&[1], &[]),
        ];
        let mut scheduler = CompletionScheduler::new(&schedules, 2).unwrap();

        assert_eq!(scheduler.admit().unwrap(), vec![0, 2]);
        scheduler.complete(0).unwrap();
        assert_eq!(scheduler.admit().unwrap(), vec![1]);
        scheduler.complete(1).unwrap();
        assert_eq!(scheduler.admit().unwrap(), vec![3]);
        scheduler.complete(2).unwrap();
        assert_eq!(scheduler.admit().unwrap(), Vec::<usize>::new());
        scheduler.complete(3).unwrap();
        assert!(scheduler.admit().unwrap().is_empty());
    }

    #[test]
    fn a_completed_step_releases_its_resource_without_waiting_for_siblings() {
        let schedules = [
            schedule(&[], &[StepResource::GpuAdapter]),
            schedule(&[], &[StepResource::GpuAdapter]),
            schedule(&[], &[]),
        ];
        let mut scheduler = CompletionScheduler::new(&schedules, 2).unwrap();

        assert_eq!(scheduler.admit().unwrap(), vec![0, 2]);
        scheduler.complete(0).unwrap();
        assert_eq!(scheduler.admit().unwrap(), vec![1]);
    }

    #[test]
    fn invalid_width_dependencies_and_completions_return_errors() {
        let schedules = [schedule(&[], &[]), schedule(&[], &[])];
        assert!(CompletionScheduler::new(&schedules, 0).is_err());

        let cyclic = [schedule(&[0], &[])];
        let mut scheduler = CompletionScheduler::new(&cyclic, 1).unwrap();
        assert_eq!(
            scheduler.admit().unwrap_err(),
            "verifier schedule cannot make progress"
        );

        let mut scheduler = CompletionScheduler::new(&schedules, 1).unwrap();
        scheduler.admit().unwrap();
        assert!(scheduler.complete(1).is_err());
        assert!(scheduler.complete(usize::MAX).is_err());
    }

    #[test]
    fn execution_admits_new_work_as_soon_as_one_dependency_completes() {
        let schedules = [schedule(&[], &[]), schedule(&[], &[]), schedule(&[1], &[])];
        let released = Arc::new((Mutex::new(false), Condvar::new()));
        let outcomes = execute_schedule(
            &schedules,
            2,
            {
                let released = Arc::clone(&released);
                move |index| {
                    if index == 0 {
                        let (lock, wake) = &*released;
                        let ready = lock.lock().unwrap();
                        let (ready, timeout) = wake
                            .wait_timeout_while(ready, Duration::from_secs(2), |ready| !*ready)
                            .unwrap();
                        if timeout.timed_out() && !*ready {
                            return Err("dependent step was held behind a wave barrier".to_string());
                        }
                    } else if index == 2 {
                        let (lock, wake) = &*released;
                        *lock.lock().unwrap() = true;
                        wake.notify_one();
                    }
                    Ok(index)
                }
            },
            |_, _| Ok(false),
        )
        .unwrap();

        assert_eq!(
            outcomes
                .into_iter()
                .map(|(index, outcome)| (index, outcome.unwrap()))
                .collect::<Vec<_>>(),
            vec![(0, 0), (1, 1), (2, 2)]
        );
    }

    #[test]
    fn execution_uses_workers_and_returns_catalog_order() {
        let coordinator = thread::current().id();
        let schedules = [schedule(&[], &[]), schedule(&[], &[]), schedule(&[], &[])];
        let reports = execute_schedule(
            &schedules,
            3,
            |_| Ok(thread::current().id()),
            |_, _| Ok(false),
        )
        .unwrap()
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
    fn fail_fast_stops_admission_but_drains_running_workers() {
        let schedules = [schedule(&[], &[]), schedule(&[], &[]), schedule(&[0], &[])];
        let outcomes = execute_schedule(&schedules, 2, Ok, |index, _| Ok(index == 0)).unwrap();

        assert_eq!(
            outcomes
                .into_iter()
                .map(|(index, outcome)| (index, outcome.unwrap()))
                .collect::<Vec<_>>(),
            vec![(0, 0), (1, 1)]
        );
    }

    #[test]
    fn worker_errors_and_panics_stop_admission_and_remain_catalog_ordered() {
        let schedules = [schedule(&[], &[]), schedule(&[], &[]), schedule(&[0], &[])];
        let outcomes = execute_schedule(
            &schedules,
            2,
            |index| -> Result<(), String> {
                if index == 0 {
                    panic!("fixture panic");
                }
                Err(format!("error-{index}"))
            },
            |_, _| Ok(false),
        )
        .unwrap();

        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0].0, 0);
        assert!(outcomes[0]
            .1
            .as_ref()
            .unwrap_err()
            .contains("fixture panic"));
        assert_eq!(outcomes[1], (1, Err("error-1".to_string())));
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
