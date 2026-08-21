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
#[path = "../../tests/verify/runner/scheduler/mod.rs"]
mod tests;
