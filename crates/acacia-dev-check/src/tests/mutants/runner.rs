use super::*;

const SCOPE: &str = "/user.slice/user-1000.slice/user@1000.service/app.slice/run-p4242-i9001.scope";

/// The files of a scope that holds the runner 4242 alone, with the run's
/// cap, with `file` holding `value` instead.
fn scope_with(file: &'static str, value: &'static str) -> impl Fn(&str) -> Result<String, String> {
    move |name| {
        let content = match name {
            _ if name == file => value,
            "cgroup.procs" => "4242\n",
            "memory.max" => "8589934592\n",
            "memory.swap.max" => "0\n",
            other => panic!("the check reads no {other}"),
        };
        Ok(content.to_string())
    }
}

fn unread(name: &str) -> Result<String, String> {
    panic!("a cgroup that is not a run scope is refused before its {name} is read")
}

#[test]
fn the_unified_path_is_the_cgroup_v2_line() {
    assert_eq!(unified_path(&format!("0::{SCOPE}\n")), Some(SCOPE));
    assert_eq!(
        unified_path("12:memory:/user.slice\n1:name=systemd:/user.slice\n0::/x.scope\n"),
        Some("/x.scope")
    );
    assert_eq!(unified_path("12:memory:/user.slice\n"), None);
}

#[test]
fn a_run_scope_holding_only_the_runner_with_the_runs_cap_is_accepted() {
    assert_eq!(check_scope(SCOPE, 4242, scope_with("cgroup.procs", "4242\n")), Ok(()));
    assert_eq!(
        check_scope("/run-u7.scope", 4242, scope_with("cgroup.procs", "4242")),
        Ok(())
    );
}

#[test]
fn a_cgroup_systemd_run_did_not_make_is_refused_unread() {
    for path in [
        "/user.slice/user-1000.slice/session-3.scope",
        "/user.slice/user-1000.slice/user@1000.service/app.slice/app-org.kde.konsole-1234.scope",
        "/user.slice/user-1000.slice/user@1000.service/app.slice/run-u7.service",
        "/user.slice/user-1000.slice/user@1000.service/app.slice/run-p4242-i9001.scope/test",
        "/",
    ] {
        assert_eq!(
            check_scope(path, 4242, unread),
            Err(format!("cgroup {path} is not a scope systemd-run made"))
        );
    }
}

#[test]
fn a_scope_with_other_processes_than_the_runner_is_refused() {
    for (procs, shown) in [("4242\n4243\n", "4242 4243"), ("4243\n", "4243"), ("", "")] {
        assert_eq!(
            check_scope(SCOPE, 4242, scope_with("cgroup.procs", procs)),
            Err(format!(
                "scope {SCOPE} holds other processes than the runner 4242 ({shown}), so it was not made for it"
            ))
        );
    }
}

#[test]
fn a_scope_without_the_runs_cap_is_refused() {
    for (file, value, expected) in [
        ("memory.max", "max\n", "8589934592"),
        ("memory.max", "4294967296\n", "8589934592"),
        ("memory.swap.max", "max\n", "0"),
    ] {
        assert_eq!(
            check_scope(SCOPE, 4242, scope_with(file, value)),
            Err(format!(
                "scope {SCOPE} has {file} {}, not the run's {expected}",
                value.trim()
            ))
        );
    }
}

#[test]
fn a_scope_file_that_cannot_be_read_refuses_the_scope() {
    let failing = |name: &str| Err(format!("read {name}: permission denied"));
    assert_eq!(
        check_scope(SCOPE, 4242, failing),
        Err("read cgroup.procs: permission denied".to_string())
    );
}

#[test]
fn population_is_read_from_cgroup_events() {
    assert_eq!(populated("populated 0\nfrozen 0\n"), Ok(false));
    assert_eq!(populated("populated 1\nfrozen 0\n"), Ok(true));
    for events in ["frozen 0\n", "populated 2\n"] {
        assert_eq!(
            populated(events),
            Err(format!("cgroup.events names no population: {events:?}"))
        );
    }
}

#[test]
fn stopping_waits_for_each_change_until_the_cgroup_is_empty() {
    let mut reads = [
        "populated 1\nfrozen 0\n",
        "populated 1\nfrozen 0\n",
        "populated 0\nfrozen 0\n",
    ]
    .into_iter();
    let mut changes = 0;
    let read = || Ok(reads.next().expect("no read after the cgroup is empty").to_string());
    let changed = || {
        changes += 1;
        Ok(())
    };
    assert_eq!(wait_until_empty(read, changed), Ok(()));
    assert_eq!(changes, 2);
}

#[test]
fn stopping_fails_when_cgroup_events_cannot_be_read_or_waited_on() {
    let unwaited = || -> Result<(), String> { panic!("an unreadable cgroup is not waited on") };
    assert_eq!(
        wait_until_empty(|| Err("read cgroup.events: gone".to_string()), unwaited),
        Err("read cgroup.events: gone".to_string())
    );
    assert_eq!(
        wait_until_empty(
            || Ok("populated 1\n".to_string()),
            || Err("poll cgroup.events: bad".to_string())
        ),
        Err("poll cgroup.events: bad".to_string())
    );
}

#[test]
fn the_runner_exits_with_the_tests_code_or_128_plus_the_signal_that_ended_it() {
    for (raw, code) in [
        (0, 0),
        (3 << 8, 3),
        (255 << 8, 255),
        (6, 134),
        (9, 137),
        (15 | 0x80, 143),
    ] {
        assert_eq!(exit_code(ExitStatus::from_raw(raw)), code, "wait status {raw:#x}");
    }
    // A stopped process is no exit a wait reports, so it fails the test.
    assert_eq!(exit_code(ExitStatus::from_raw(0x137f)), 1);
}
