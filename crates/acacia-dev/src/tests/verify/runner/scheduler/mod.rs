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
        optional_capability: false,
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
        schedule(&[], &[StepResource::CoreClr]),
        schedule(&[], &[StepResource::CoreClr]),
        schedule(&[], &[]),
    ];
    let mut scheduler = CompletionScheduler::new(&schedules, 2).unwrap();

    assert_eq!(scheduler.admit().unwrap(), vec![0, 2]);
    scheduler.complete(0).unwrap();
    assert_eq!(scheduler.admit().unwrap(), vec![1]);
}

#[test]
fn project_builds_and_gpu_consumers_do_not_overlap() {
    let catalog = crate::verify::VerifyTier::AllAvailable.steps();
    for (resource, ids) in [
        (
            StepResource::ProjectPlayBuild,
            &[
                "editor.declaration-reload",
                "editor.project-play",
                "coreclr.mixed-scripted-play",
            ][..],
        ),
        (
            StepResource::Gpu,
            &[
                "editor.declaration-reload",
                "fast.editor-shell-tests",
                "fast.editor-runtime-tests",
                "gpu.runtime-offscreen-render",
            ][..],
        ),
    ] {
        let mut steps = catalog
            .iter()
            .filter(|step| ids.contains(&step.id.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(steps.len(), ids.len());
        for step in &steps {
            assert!(
                step.scheduling_resources().contains(&resource),
                "{} must retain {} until completion",
                step.id.as_str(),
                resource.name()
            );
        }
        steps.push(crate::verify::step::Step::command(
            "fixture.unrelated",
            "unrelated",
            "true",
            vec![],
        ));
        let schedules = crate::verify::schedule::step_schedules(&steps);
        let mut scheduler = CompletionScheduler::new(&schedules, 4).unwrap();

        assert_eq!(scheduler.admit().unwrap(), vec![0, ids.len()]);
        scheduler.complete(ids.len()).unwrap();
        assert!(scheduler.admit().unwrap().is_empty());
        for current in 0..ids.len() {
            assert!(scheduler.admit().unwrap().is_empty());
            scheduler.complete(current).unwrap();
            let next = scheduler.admit().unwrap();
            if current + 1 < ids.len() {
                assert_eq!(next, vec![current + 1]);
            } else {
                assert!(next.is_empty());
            }
        }
    }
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
