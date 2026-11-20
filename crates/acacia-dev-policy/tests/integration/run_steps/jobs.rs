//! `--jobs` runs independent steps side by side, keeps steps that share a
//! resource apart and starts a consumer only once its producers are done.

use super::*;

fn jobs_environment_catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("rows.jsonl"),
        json!({
            "id": "jobs.row",
            "command": ["sh", "-ec", concat!(
                "test \"$ACACIA_CHECK_JOBS\" = \"$EXPECTED_JOBS\"\n",
                "printf '%s\\n' \"$ACACIA_CHECK_JOBS\" > \"$RUN_STEPS_STATE/row-jobs\""
            )],
            "timeout": 30,
            "tiers": ["jobs"],
            "host": ["any"]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("jobs")]
[metadata("rows=fixture")]
rows:
    @printf '%s\n' "$ACACIA_CHECK_JOBS" > "$RUN_STEPS_STATE/generator-jobs"
    @jq -c --arg jobs "$ACACIA_CHECK_JOBS" '.env = {"EXPECTED_JOBS": $jobs}' rows.jsonl

[group("jobs")]
[metadata("id=jobs.recipe", "timeout=30", "host=any")]
recipe:
    @printf '%s\n' "$ACACIA_CHECK_JOBS" > "$RUN_STEPS_STATE/recipe-jobs"
"#,
    )
    .unwrap();
    catalog
}

fn assert_jobs_exported(catalog: &Catalog, expected: &str) {
    for state in ["generator-jobs", "recipe-jobs", "row-jobs"] {
        assert_eq!(
            catalog.state(state).unwrap(),
            format!("{expected}\n"),
            "{state}"
        );
    }
}

fn assert_plan_jobs(output: &Output, expected: &str) {
    assert_exit(output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let row = plan["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "jobs.row")
        .unwrap();
    assert_eq!(row["env"]["EXPECTED_JOBS"], expected);
}

#[test]
fn jobs_default_and_environment_width_reach_generators_recipes_and_rows() {
    for value in [None, Some("4")] {
        let catalog = jobs_environment_catalog();
        let mut plan = catalog.command(&["plan", "jobs", "--json"]);
        let mut check = catalog.command(&["check", "jobs"]);
        if let Some(value) = value {
            plan.env("ACACIA_CHECK_JOBS", value);
            check.env("ACACIA_CHECK_JOBS", value);
        }
        let expected = value.unwrap_or("1");
        assert_plan_jobs(&plan.output().unwrap(), expected);
        assert_exit(&check.output().unwrap(), 0);
        assert_jobs_exported(&catalog, expected);
    }
}

#[test]
fn jobs_overrides_the_environment_for_both_plan_and_check() {
    for inherited in ["2", "invalid"] {
        let catalog = jobs_environment_catalog();
        let plan = catalog
            .command(&["plan", "jobs", "--jobs=3", "--json"])
            .env("ACACIA_CHECK_JOBS", inherited)
            .output()
            .unwrap();
        assert_plan_jobs(&plan, "3");
        let output = catalog
            .command(&["check", "jobs", "--jobs", "3"])
            .env("ACACIA_CHECK_JOBS", inherited)
            .output()
            .unwrap();
        assert_exit(&output, 0);
        assert_jobs_exported(&catalog, "3");
    }
}

#[test]
fn jobs_environment_default_schedules_steps_side_by_side() {
    let output = Catalog::new()
        .command(&["check", "jobs"])
        .env("ACACIA_CHECK_JOBS", "2")
        .output()
        .unwrap();
    assert_exit(&output, 0);
    assert_lane_taken_in_turn(&output);
}

#[test]
fn jobs_environment_rejects_invalid_widths_in_plan_and_check() {
    let catalog = Catalog::new();
    for mode in ["plan", "check"] {
        for value in ["", "0", "01", "-1", "+2", "two", " 2", "1.5"] {
            let output = catalog
                .command(&[mode, "basic"])
                .env("ACACIA_CHECK_JOBS", value)
                .output()
                .unwrap();
            assert_exit(&output, 2);
            assert!(stdout(&output).is_empty());
            assert!(stderr(&output).contains("ACACIA_CHECK_JOBS must be a positive integer"));
        }
    }
}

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

#[test]
fn jobs_takes_a_positive_whole_number() {
    let catalog = Catalog::new();
    for args in [
        &["check", "basic", "--jobs", "0"][..],
        &["check", "basic", "--jobs", "01"],
        &["check", "basic", "--jobs", "two"],
        &["check", "basic", "--jobs=-1"],
        &["check", "basic", "--jobs="],
        &["check", "basic", "--jobs"],
        &["plan", "basic", "--jobs", "0"],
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
