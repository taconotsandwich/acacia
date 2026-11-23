use super::*;

fn step(id: &str, script: &str) -> Value {
    json!({
        "id": id, "command": ["sh", "-ec", script], "timeout": 60,
        "tiers": ["profiled"], "host": ["any"]
    })
}

#[test]
fn check_lists_each_worker_and_its_exact_cpu_time_under_profile() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("profiled")]
[metadata("rows=fixture")]
rows:
    @cat rows.jsonl
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("rows.jsonl"),
        [
            step(
                "profiled.busy",
                "i=0; while [ $i -lt 300000 ]; do i=$((i + 1)); done",
            ),
            step("profiled.idle", "sleep 1"),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n"),
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let output = catalog
        .command(&["check", "profiled"])
        .env("ACACIA_PROFILE", profile.path())
        .output()
        .unwrap();
    assert_exit(&output, 0);

    let workers = fs::read_to_string(profile.path().join("workers")).unwrap();
    let mut listed = workers
        .lines()
        .map(|line| {
            let [pid, id] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{workers}");
            };
            assert!(pid.parse::<u32>().unwrap() > 1, "{workers}");
            id
        })
        .collect::<Vec<_>>();
    listed.sort();
    assert_eq!(listed, ["profiled.busy", "profiled.idle"], "{workers}");

    let cpu = fs::read_to_string(profile.path().join("step-cpu")).unwrap();
    let mut seconds = cpu
        .lines()
        .map(|line| {
            let [id, wall, cpu] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{cpu}");
            };
            wall.parse::<u64>().unwrap();
            (id.to_owned(), cpu.parse::<f64>().unwrap())
        })
        .collect::<Vec<_>>();
    seconds.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(seconds.len(), 2, "{cpu}");
    assert_eq!(seconds[0].0, "profiled.busy", "{cpu}");
    assert!(seconds[0].1 > 0.1, "{cpu}");
    assert_eq!(seconds[1].0, "profiled.idle", "{cpu}");
    assert!(seconds[1].1 < seconds[0].1, "{cpu}");
}

#[test]
fn steps_under_profile_do_not_see_its_folder() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("profiled")]
[metadata("rows=fixture")]
rows:
    @cat rows.jsonl
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("rows.jsonl"),
        step("profiled.nested", r#"[ -z "${ACACIA_PROFILE+set}" ]"#).to_string(),
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let output = catalog
        .command(&["check", "profiled"])
        .env("ACACIA_PROFILE", profile.path())
        .output()
        .unwrap();
    assert_exit(&output, 0);
    let workers = fs::read_to_string(profile.path().join("workers")).unwrap();
    assert!(workers.ends_with("\tprofiled.nested\n"), "{workers}");
}
