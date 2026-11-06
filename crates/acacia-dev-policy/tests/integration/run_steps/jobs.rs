//! `--jobs` runs independent steps side by side, keeps steps that share a
//! resource apart, runs an exclusive step alone and starts a consumer only
//! once its producers are done.

use super::*;

#[test]
fn jobs_runs_steps_side_by_side_but_never_two_holders_of_one_resource() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "jobs", "--jobs", "2"]);
    assert_exit(&output, 0);
    assert_step(&output, "jobs.lane-first", "passed", "");
    assert_step(&output, "jobs.beside", "passed", "");
    assert_step(&output, "jobs.lane-second", "passed", "");
    assert_lane_taken_in_turn(&output);
    assert!(stdout(&output).ends_with(
        "run-steps: 3 passed, 0 failed, 0 timed out, 0 unavailable, 0 not run, \
                 0 left out for other hosts\n"
    ));

    let wider = catalog.run(&["check", "jobs", "--jobs=3"]);
    assert_exit(&wider, 0);
    assert_lane_taken_in_turn(&wider);
}

/// lane-first and beside each wait for the other's marker, so both passing
/// proves they overlapped; lane-second requires lane-first's done marker, so
/// its passing proves the lane was never held twice. The report order shows
/// the holders finished in turn.
fn assert_lane_taken_in_turn(output: &Output) {
    let ran = ran(output);
    let position = |id: &str| {
        ran.iter()
            .position(|step| step == id)
            .unwrap_or_else(|| panic!("{id} did not finish: {ran:?}"))
    };
    assert!(
        position("jobs.lane-first") < position("jobs.lane-second"),
        "{ran:?}"
    );
}

#[test]
fn jobs_starts_a_consumer_only_once_its_producer_is_done() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "deps", "--jobs", "4"]);
    assert_exit(&output, 0);
    let mut finished = ran(&output);
    finished.sort();
    assert_eq!(
        finished,
        [
            "deps.consumer",
            "deps.other",
            "deps.producer",
            "deps.second"
        ]
    );
    let runs = catalog.state("runs").unwrap();
    let lines = runs.lines().collect::<Vec<_>>();
    let at = |name: &str| {
        lines
            .iter()
            .position(|line| line.split_whitespace().next() == Some(name))
            .unwrap_or_else(|| panic!("{name} did not run:\n{runs}"))
    };
    assert_eq!(lines.len(), 4, "{runs}");
    assert!(at("producer") < at("consumer"), "{runs}");
    assert!(at("producer") < at("second"), "{runs}");
}

#[test]
fn plan_names_the_resources_a_step_holds() {
    let output = Catalog::new().run(&["plan", "jobs"]);
    assert_exit(&output, 0);
    assert_eq!(
        stdout(&output),
        "tier jobs: 3 steps\n\
         jobs.lane-first  Holds the lane until the step beside it has started  \
         (timeout 30s; resource lane)\n\
         jobs.lane-second  Takes the lane once the first holder is done  \
         (timeout 30s; resource lane)\n\
         jobs.beside  Runs beside the lane holder  (timeout 30s)\n"
    );
}

/// Without the flag all three would start together. The exclusive step waits
/// until the first is done, and the last waits for the exclusive step even
/// though a slot is free beside the first.
#[test]
fn an_exclusive_step_runs_alone_and_the_steps_after_it_wait() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "exclusive", "--jobs", "3"]);
    assert_exit(&output, 0);
    assert_eq!(
        catalog.state("order").unwrap(),
        "start first\nend first\nstart alone\nend alone\nstart last\nend last\n"
    );
}

#[test]
fn plan_marks_an_exclusive_step() {
    let output = Catalog::new().run(&["plan", "exclusive"]);
    assert_exit(&output, 0);
    assert_eq!(
        stdout(&output),
        "tier exclusive: 3 steps\n\
         exclusive.first  Runs first, beside nothing exclusive  (timeout 30s)\n\
         exclusive.alone  Runs with nothing beside it  (timeout 30s; exclusive)\n\
         exclusive.last  Waits for the exclusive step before it  (timeout 30s)\n"
    );
}

#[test]
fn jobs_takes_a_positive_whole_number_and_only_in_check() {
    let catalog = Catalog::new();
    for args in [
        &["check", "basic", "--jobs", "0"][..],
        &["check", "basic", "--jobs", "01"],
        &["check", "basic", "--jobs", "two"],
        &["check", "basic", "--jobs=-1"],
        &["check", "basic", "--jobs="],
        &["check", "basic", "--jobs"],
        &["plan", "basic", "--jobs", "2"],
    ] {
        let output = catalog.run(args);
        assert_exit(&output, 2);
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(
            stderr(&output).starts_with("usage: run-steps <justfile> check <tier>..."),
            "{args:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn a_signal_stops_every_running_step_and_then_the_runner() {
    let catalog = Catalog::new();
    let child = catalog
        .command(&["check", "signal", "--jobs", "2"])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while (catalog.state("signal.pid").is_none() || catalog.state("beside.pid").is_none())
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(50));
    }
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    for (id, state) in [
        ("signal.wait", "signal.pid"),
        ("signal.beside", "beside.pid"),
    ] {
        let pid = catalog
            .state(state)
            .unwrap_or_else(|| panic!("{id} never started:\n{}", stderr(&output)));
        assert_step(&output, id, "failed", "interrupted)");
        assert!(!alive(pid.trim()), "{id}'s {pid} outlived the runner");
    }
}
