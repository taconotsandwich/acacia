//! A step the runner stops gets TERM once, and KILL once the grace period
//! after it is over. Each step leaves a child that counts the TERMs it gets
//! and runs on until KILL.

use super::*;

const GRACE: Duration = Duration::from_secs(10);

#[test]
fn a_timed_out_step_gets_term_once_then_kill_after_the_grace_period() {
    let catalog = Catalog::new();
    let started = Instant::now();
    let output = catalog.run(&["check", "stubborn", "--only", "timeout"]);
    let elapsed = started.elapsed();
    assert_exit(&output, 1);
    assert_step(
        &output,
        "stubborn.timeout",
        "timed-out",
        "outlived the 5s timeout)",
    );
    assert_stopped_once(&catalog, "timeout");
    assert!(elapsed >= GRACE, "KILL came {elapsed:?} after the start");
}

#[test]
fn an_interrupted_step_gets_term_once_then_kill_after_the_grace_period() {
    let catalog = Catalog::new();
    let child = catalog
        .command(&["check", "stubborn", "--only", "wait"])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("wait.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let stopped = Instant::now();
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    let elapsed = stopped.elapsed();
    assert_exit(&output, 143);
    assert_step(&output, "stubborn.wait", "failed", "interrupted)");
    assert_stopped_once(&catalog, "wait");
    assert!(elapsed >= GRACE, "KILL came {elapsed:?} after TERM");
}

#[track_caller]
fn assert_stopped_once(catalog: &Catalog, name: &str) {
    let pid = catalog
        .state(&format!("{name}.pid"))
        .unwrap_or_else(|| panic!("the {name} child never started"));
    assert_eq!(
        catalog.state(&format!("{name}.terms")).as_deref(),
        Some("TERM\n"),
        "the {name} child's TERMs"
    );
    assert!(!alive(pid.trim()), "the {name} child {pid} outlived KILL");
}
