//! Build groups: the steps of one group run side by side, and with
//! `--free-builds` their test executables, or their folder, go once the
//! last has ended.

use super::*;

#[test]
fn a_build_group_runs_side_by_side_after_its_producers() {
    let catalog = Catalog::new();
    let plan = catalog.run(&["plan", "groups"]);
    assert_exit(&plan, 0);
    assert_eq!(
        stdout(&plan),
        "tier groups: 6 steps\n\
         groups.a-first  Builds group A first  (timeout 30s; build group A)\n\
         groups.a-second  Builds group A again  (timeout 30s; build group A)\n\
         groups.alone  Builds no group  (timeout 30s)\n\
         groups.b-first  Builds group B  (timeout 30s; build group B)\n\
         groups.made  Makes what the second step of group B needs  (timeout 30s)\n\
         groups.b-second  Needs what group B's other step does not  \
         (timeout 30s; after groups.made; build group B)\n"
    );

    let check = catalog.run(&["check", "groups"]);
    assert_exit(&check, 0);
    assert_eq!(
        ran(&check),
        [
            "groups.a-first",
            "groups.a-second",
            "groups.alone",
            "groups.b-first",
            "groups.made",
            "groups.b-second"
        ]
    );

    let json = catalog.run(&["plan", "free", "--only", "first", "--json"]);
    assert_exit(&json, 0);
    let plan: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(plan["steps"][0]["group"], "F");
    assert_eq!(plan["steps"][0]["list"], json!(["sh", "list.sh", "first"]));
    let folder = catalog.dir.path().join("state/target/folder");
    assert_eq!(plan["steps"][0]["folder"], folder.to_str().unwrap());
    let alone = catalog.run(&["plan", "groups", "--only", "alone", "--json"]);
    let plan: Value = serde_json::from_slice(&alone.stdout).unwrap();
    for field in ["group", "list", "folder"] {
        assert_eq!(plan["steps"][0][field], Value::Null, "{field}");
    }
}

/// Group F's steps hold the lane, the second fails, and `free.lane` takes
/// the lane after them. Group G's list starts compiling after it reported
/// one executable, and its second step never starts its script. Steps of
/// both build in one folder.
#[test]
fn free_builds_removes_the_test_executables_each_group_listed() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&[
        "check",
        "free",
        "--keep-going",
        "--free-builds",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 1);
    assert_step(&output, "free.first", "passed", "");
    assert_step(&output, "free.second", "failed", "exit 1)");
    assert_step(&output, "free.lane", "passed", "");
    assert_step(&output, "free.stale", "passed", "");
    assert_step(&output, "free.absent", "unavailable", "probe `absent`");
    let stdout = stdout(&output);
    let state = catalog.dir.path().join("state");
    for line in [
        "run-steps: freed 2 test executables, 0 MiB, of build group F\n".to_owned(),
        "run-steps: freed 1 test executable, 0 MiB, of build group G\n".to_owned(),
        format!(
            "run-steps: freed build folder {}/target/folder, 0 MiB\n",
            state.display()
        ),
    ] {
        assert!(stdout.contains(&line), "{stdout}");
    }
    assert!(!state.join("target/folder").exists());
    assert!(
        stdout.ends_with(", 0 left out for other hosts\n"),
        "{stdout}"
    );

    let debug = catalog.root().join("state/target/debug");
    for gone in ["deps/first-0123", "deps/second-0123", "deps/stale-0123"] {
        assert!(!debug.join(gone).exists(), "{gone} is left");
    }
    for kept in [
        "deps/libshared.rlib",
        "deps/first-late",
        "deps/second-late",
        "deps/stale-late",
        "first",
        "second",
        "stale",
    ] {
        assert!(debug.join(kept).exists(), "{kept} is gone");
    }

    let order = catalog.state("order").unwrap();
    let lines = order.lines().collect::<Vec<_>>();
    let at = |line: &str| {
        lines
            .iter()
            .position(|other| *other == line)
            .unwrap_or_else(|| panic!("no `{line}` in:\n{order}"))
    };
    assert!(
        at("list first") < at("lane") && at("list second") < at("lane"),
        "{order}"
    );
    assert_eq!(lines.len(), 4, "{order}");

    let log = |group: &str| fs::read_to_string(logs.join("build-groups").join(group)).unwrap();
    let first = log("0.log");
    assert!(first.starts_with("build group F\n$ "), "{first}");
    assert!(
        first.ends_with(&format!(
            "removed {0}/target/debug/deps/first-0123\n\
             removed {0}/target/debug/deps/second-0123\n",
            state.display()
        )),
        "{first}"
    );
    let stale = log("1.log");
    assert!(
        stale.contains("stopped: cargo started compiling\n")
            && stale.ends_with(&format!(
                "removed {}/target/debug/deps/stale-0123\n",
                state.display()
            )),
        "{stale}"
    );
}

#[test]
fn without_free_builds_a_check_removes_nothing() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "free", "--keep-going"]);
    assert_exit(&output, 1);
    assert!(!stdout(&output).contains("freed"), "{}", stdout(&output));
    let target = catalog.root().join("state/target");
    for kept in [
        "debug/deps/first-0123",
        "debug/deps/second-0123",
        "debug/deps/stale-0123",
        "folder",
    ] {
        assert!(target.join(kept).exists(), "{kept} is gone");
    }
    assert_eq!(catalog.state("order").as_deref(), Some("lane\n"));
}

#[test]
fn free_builds_is_an_option_of_check_only() {
    let output = Catalog::new().run(&["plan", "free", "--free-builds"]);
    assert_exit(&output, 2);
    assert!(
        stderr(&output).starts_with("usage: run-steps <justfile> check <tier>..."),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_signal_stops_the_list_of_a_group_being_freed_and_then_the_runner() {
    let catalog = Catalog::new();
    let child = catalog
        .command(&["check", "free-hang", "--free-builds"])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("list.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    assert_step(&output, "free.hang", "passed", "");
    for name in ["list.pid", "sleep.pid"] {
        let pid = catalog
            .state(name)
            .unwrap_or_else(|| panic!("the list wrote no {name}:\n{}", stderr(&output)));
        assert!(!alive(pid.trim()), "{name} {pid} outlived the runner");
    }
}
