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
        let output = catalog
            .command(&["check", "admission", "--jobs", "1"])
            .env("ACACIA_CHECK_RATIO", "1:2")
            .output()
            .unwrap();
        assert_exit(&output, 0);
        for id in ["admission.blocked", "admission.release", "admission.last"] {
            assert_step(&output, id, "passed", "");
        }
    }
}

#[test]
fn lock_waits_never_admit_more_than_twice_the_width() {
    assert_admission_limit(Some("1:2"), 4);
}

#[test]
fn lock_waits_count_toward_the_width_without_the_one_to_two_ratio() {
    for ratio in [None, Some("1:1"), Some("2:1")] {
        assert_admission_limit(ratio, 2);
    }
}

fn assert_admission_limit(ratio: Option<&str>, limit: usize) {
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
    let mut command = catalog.command(&["check", "admission", "--jobs", "2"]);
    if let Some(ratio) = ratio {
        command.env("ACACIA_CHECK_RATIO", ratio);
    } else {
        command.env_remove("ACACIA_CHECK_RATIO");
    }
    let child = command.spawn().unwrap();
    let last = format!("started-{}", limit - 1);
    let beyond = format!("started-{limit}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while catalog.state(&last).is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_secs(2));
    let last_started = catalog.state(&last).is_some();
    let beyond_started = catalog.state(&beyond).is_some();
    fs::write(catalog.root().join("state/release"), "").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 0);
    assert!(last_started, "ratio {ratio:?}: {}", stdout(&output));
    assert!(!beyond_started, "ratio {ratio:?}: {}", stdout(&output));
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
    let output = catalog
        .command(&["check", "admission", "--jobs", "1"])
        .env("ACACIA_CHECK_RATIO", "1:2")
        .output()
        .unwrap();
    assert_exit(&output, 0);
    assert_step(&output, "admission.shared", "passed", "");
}
