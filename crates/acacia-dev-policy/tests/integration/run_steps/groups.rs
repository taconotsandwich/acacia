//! Build groups: the steps of one group run side by side, and their test
//! executables, or their folder, go once the last has ended.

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
    assert_eq!(plan["steps"][0]["folders"], json!([folder.to_str().unwrap()]));
    let alone = catalog.run(&["plan", "groups", "--only", "alone", "--json"]);
    let plan: Value = serde_json::from_slice(&alone.stdout).unwrap();
    assert_eq!(plan["steps"][0]["folders"], json!([]));
    for field in ["group", "list"] {
        assert_eq!(plan["steps"][0][field], Value::Null, "{field}");
    }
}

/// Group F's steps hold the lane, the second fails, and `free.lane` takes
/// the lane after them. Group G's list starts compiling after it reported
/// one executable, and its second step never starts its script. Steps of
/// both build in one folder.
#[test]
fn a_check_removes_the_test_executables_each_group_listed() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&["check", "free", "--keep-going", "--log-dir", logs.to_str().unwrap()]);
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
    assert!(stdout.ends_with(", 0 left out for other hosts\n"), "{stdout}");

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
            && stale.ends_with(&format!("removed {}/target/debug/deps/stale-0123\n", state.display())),
        "{stale}"
    );
    let steps_json: Value = serde_json::from_str(&fs::read_to_string(logs.join("steps.json")).unwrap()).unwrap();
    let step_group = |id: &str| {
        steps_json["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap()["build_group"]
            .clone()
    };
    assert_eq!(step_group("free.first"), json!("F"));
    assert_eq!(step_group("free.lane"), Value::Null);
    assert_eq!(step_group("free.stale"), json!("G"));
    let bg = steps_json["build_groups"].as_array().unwrap();
    let group_entry = |name: &str| bg.iter().find(|g| g["group"] == name).unwrap();
    assert_eq!(group_entry("F")["freed_executables"], 2);
    assert_eq!(group_entry("G")["freed_executables"], 1);
}

/// A step given --env builds under the caller's variables, so the check keeps
/// its test executables and runs no list for it; its build folder still goes.
#[test]
fn a_check_keeps_the_test_executables_of_steps_given_variables() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "free", "--step", "free.first", "--env", "STEP_VALUE=x"]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["free.first"]);
    let text = stdout(&output);
    let state = catalog.dir.path().join("state");
    assert!(!text.contains("of build group F"), "{text}");
    assert!(
        text.contains(&format!(
            "run-steps: freed build folder {}/target/folder, 0 MiB\n",
            state.display()
        )),
        "{text}"
    );
    assert!(!state.join("target/folder").exists());
    assert!(state.join("target/debug/deps/first-0123").exists());
    assert_eq!(catalog.state("order"), None);
}

#[test]
fn a_signal_stops_the_list_of_a_group_being_freed_and_then_the_runner() {
    let catalog = Catalog::new();
    let child = catalog.command(&["check", "free-hang"]).spawn().unwrap();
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

#[test]
fn a_check_frees_test_artifacts_reported_with_windows_separators() {
    let catalog = Catalog::new();
    let output = catalog
        .command(&["check", "free", "--keep-going"])
        .env("RUN_STEPS_WINDOWS_PATHS", "1")
        .output()
        .unwrap();
    assert_exit(&output, 1);
    let text = stdout(&output);
    for group in [
        "freed 2 test executables, 0 MiB, of build group F",
        "freed 1 test executable, 0 MiB, of build group G",
    ] {
        assert!(text.contains(group), "{text}");
    }
    let debug = catalog.root().join("state/target/debug");
    for gone in ["deps/first-0123", "deps/second-0123", "deps/stale-0123"] {
        assert!(!debug.join(gone).exists(), "{gone} is left");
    }
    for kept in ["deps/libshared.rlib", "deps/first-late", "first"] {
        assert!(debug.join(kept).exists(), "{kept} is gone");
    }
}

#[test]
fn folder_groups_wait_for_their_last_consumer_across_tiers() {
    let catalog = Catalog::new();
    let source = r#"
[metadata("groups=folders")]
folders:
    @echo '{"id":"made","folders":["__STATE__/target/a","__STATE__/target/b"]}'
    @echo '{"id":"early","folders":["__STATE__/target/a"]}'
    @echo '{"id":"late","folders":["__STATE__/target/a","__STATE__/target/b"]}'

[group("first")]
[metadata("id=made", "timeout=30", "host=any", "resource=lane")]
made:
    @mkdir -p "$RUN_STEPS_STATE/target/a" "$RUN_STEPS_STATE/target/b"
    @touch "$RUN_STEPS_STATE/target/a/bin" "$RUN_STEPS_STATE/target/b/bin"

[group("first")]
[metadata("id=early", "timeout=30", "host=any", "resource=lane")]
early: made
    @test -f "$RUN_STEPS_STATE/target/a/bin"

[group("second")]
[metadata("id=gone", "timeout=30", "host=any", "resource=lane")]
gone: late
    @test ! -e "$RUN_STEPS_STATE/target/a"
    @test ! -e "$RUN_STEPS_STATE/target/b"

[group("second")]
[metadata("id=late", "timeout=30", "host=any", "resource=lane")]
late: made
    @test -f "$RUN_STEPS_STATE/target/a/bin"
    @test -f "$RUN_STEPS_STATE/target/b/bin"
"#;
    fs::write(
        catalog.root().join("justfile"),
        source.replace("__STATE__", catalog.root().join("state").to_str().unwrap()),
    )
    .unwrap();
    let output = catalog.run(&["check", "first", "second"]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["made", "early", "late", "gone"]);
    let text = stdout(&output);
    let late = text.find("passed      late ").unwrap();
    for folder in ["a", "b"] {
        let path = catalog.root().join("state/target").join(folder);
        let freed = text
            .find(&format!("run-steps: freed build folder {},", path.display()))
            .unwrap_or_else(|| panic!("{text}"));
        assert!(late < freed, "{text}");
        assert!(!path.exists(), "{} is left", path.display());
    }
}

#[test]
fn published_executor_readers_delay_cleanup_until_their_last_use() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"
[metadata("groups=readers")]
readers:
    @echo '{"id":"built","group":"F","list":["sh","list.sh","first"]}'
    @echo '{"id":"reader","reads":["F"]}'

[group("any")]
[metadata("id=built", "timeout=30", "host=any", "resource=lane")]
built:
    @mkdir -p "$RUN_STEPS_STATE/target/debug/deps"
    @touch "$RUN_STEPS_STATE/target/debug/deps/first-0123"

[group("any")]
[metadata("id=reader", "timeout=30", "host=any", "resource=lane")]
reader: built
    @test -f "$RUN_STEPS_STATE/target/debug/deps/first-0123"
    @echo read >>"$RUN_STEPS_STATE/order"

[group("any")]
[metadata("id=gone", "timeout=30", "host=any", "resource=lane")]
gone: reader
    @test ! -e "$RUN_STEPS_STATE/target/debug/deps/first-0123"
"#,
    )
    .unwrap();
    let output = catalog.run(&["check", "any", "--jobs", "1"]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["built", "reader", "gone"]);
    let order = catalog.state("order").unwrap();
    assert_eq!(order.lines().collect::<Vec<_>>(), ["read", "list first"]);
    assert!(!catalog.root().join("state/target/debug/deps/first-0123").exists());
}

#[test]
fn an_executor_reader_requires_a_known_build_group() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"
[metadata("groups=readers")]
readers:
    @echo '{"id":"reader","reads":["missing"]}'
[group("any")]
[metadata("id=reader", "timeout=30", "host=any")]
reader:
    @true
"#,
    )
    .unwrap();
    let output = catalog.run(&["plan", "any"]);
    assert_exit(&output, 2);
    assert!(stderr(&output).contains("reads unknown build group"));
}

#[test]
fn executor_readers_require_an_array_of_group_names() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"
[metadata("groups=readers")]
readers:
    @echo '{"id":"reader","reads":false}'
[group("any")]
[metadata("id=reader", "timeout=30", "host=any")]
reader:
    @true
"#,
    )
    .unwrap();
    let output = catalog.run(&["plan", "any"]);
    assert_exit(&output, 2);
    assert!(stderr(&output).contains("reads must be an array"));
}
