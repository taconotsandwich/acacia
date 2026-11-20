use super::*;

fn step(id: &str, script: &str, timeout: u64) -> Value {
    json!({
        "id": id, "command": ["sh", "-ec", script], "timeout": timeout,
        "tiers": ["admission"], "host": ["any"]
    })
}

fn admission_catalog(rows: &[Value]) -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("admission")]
[metadata("rows=fixture")]
rows:
    @cat rows.jsonl
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("rows.jsonl"),
        rows.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    catalog
}

#[test]
fn lock_waits_free_slots_and_resumed_work_takes_its_slot_back() {
    for timeout in [0, 30] {
        let catalog = admission_catalog(&[
            step(
                "admission.blocked",
                r#"printf '    Blocking waiting for file lock on build directory\n'
tries=0
while [ ! -f "$RUN_STEPS_STATE/release" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || exit 3
    sleep 0.05
done
printf '    Checking resumed work\n'
: > "$RUN_STEPS_STATE/resumed"
sleep 4
: > "$RUN_STEPS_STATE/finished"
"#,
                timeout,
            ),
            step(
                "admission.release",
                r#": > "$RUN_STEPS_STATE/release"
tries=0
while [ ! -f "$RUN_STEPS_STATE/resumed" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || exit 3
    sleep 0.05
done
sleep 2
"#,
                30,
            ),
            step(
                "admission.last",
                "test -f \"$RUN_STEPS_STATE/finished\"",
                30,
            ),
        ]);
        let output = catalog.run(&["check", "admission", "--jobs", "1"]);
        assert_exit(&output, 0);
        for id in ["admission.blocked", "admission.release", "admission.last"] {
            assert_step(&output, id, "passed", "");
        }
    }
}

#[test]
fn lock_waits_never_admit_more_than_twice_the_width() {
    let mut rows = (0..5)
        .map(|index| {
            step(
                &format!("admission.blocked-{index}"),
                &format!(
                    r#": > "$RUN_STEPS_STATE/started-{index}"
printf '    Blocking waiting for file lock on build directory\n'
tries=0
while [ ! -f "$RUN_STEPS_STATE/release" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 300 ] || exit 3
    sleep 0.05
done
"#,
                ),
                30,
            )
        })
        .collect::<Vec<_>>();
    rows.push(step("admission.last", "true", 30));
    let catalog = admission_catalog(&rows);
    let child = catalog
        .command(&["check", "admission", "--jobs", "2"])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while catalog.state("started-3").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_secs(2));
    let fourth_started = catalog.state("started-3").is_some();
    let fifth_started = catalog.state("started-4").is_some();
    fs::write(catalog.root().join("state/release"), "").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 0);
    assert!(fourth_started, "{}", stdout(&output));
    assert!(!fifth_started, "{}", stdout(&output));
}

#[test]
fn a_blocked_step_keeps_its_resources() {
    let mut blocked = step(
        "admission.blocked",
        r#"printf '    Blocking waiting for file lock on build directory\n'
tries=0
while [ ! -f "$RUN_STEPS_STATE/release" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || exit 3
    sleep 0.05
done
: > "$RUN_STEPS_STATE/finished"
"#,
        30,
    );
    blocked["resource"] = json!(["shared"]);
    let mut shared = step(
        "admission.shared",
        "test -f \"$RUN_STEPS_STATE/finished\"",
        30,
    );
    shared["resource"] = json!(["shared"]);
    let catalog = admission_catalog(&[
        blocked,
        shared,
        step("admission.release", ": > \"$RUN_STEPS_STATE/release\"", 30),
    ]);
    let output = catalog.run(&["check", "admission", "--jobs", "1"]);
    assert_exit(&output, 0);
    assert_step(&output, "admission.shared", "passed", "");
}

#[test]
fn blocked_work_still_waits_for_exclusive_steps_and_keeps_them_waiting() {
    for exclusive_first in [false, true] {
        let mut first = step(
            "admission.first",
            concat!(
                "printf '    Blocking waiting for file lock on build directory\\n'\n",
                "sleep 3\n: > \"$RUN_STEPS_STATE/first-finished\""
            ),
            30,
        );
        let mut second = step(
            "admission.second",
            concat!(
                "test -f \"$RUN_STEPS_STATE/first-finished\"\n",
                ": > \"$RUN_STEPS_STATE/second-finished\""
            ),
            30,
        );
        first["exclusive"] = json!(exclusive_first);
        second["exclusive"] = json!(!exclusive_first);
        let catalog = admission_catalog(&[
            first,
            second,
            step(
                "admission.last",
                "test -f \"$RUN_STEPS_STATE/second-finished\"",
                30,
            ),
        ]);
        assert_exit(&catalog.run(&["check", "admission", "--jobs", "1"]), 0);
    }
}
