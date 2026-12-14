use super::*;

fn budget() -> Budget {
    Budget {
        allocated: 8.0,
        period: Duration::from_millis(100),
        clock_ticks: 100,
        host_cpus: 16,
    }
}
fn window(busy: u64, own: u64) -> (Snapshot, Snapshot) {
    let before = Snapshot {
        cpu: [1_000; 8],
        own_usec: 1_000_000,
        at: Instant::now(),
        read_span: Duration::ZERO,
    };
    let mut after = before.clone();
    after.cpu[0] += busy;
    after.cpu[3] += 1_600_u64.saturating_sub(busy);
    after.own_usec += own;
    after.at += Duration::from_secs(1);
    (before, after)
}

#[test]
fn reservation_attestation_is_required_before_telemetry() {
    assert!(Session::begin(false).unwrap_err().contains("--quiet"));
}

#[test]
fn full_capped_worker_usage_is_not_competing_load() {
    let (before, after) = window(800, 8_000_000);
    assert_eq!(assess(&before, &after, budget(), false).unwrap(), None);
    assert!(
        assess(&before, &after, budget(), true)
            .unwrap()
            .unwrap()
            .contains("not idle")
    );
}

#[test]
fn initial_idle_sample_and_external_busy_windows_are_distinct() {
    let (before, after) = window(10, 20_000);
    assert_eq!(assess(&before, &after, budget(), true).unwrap(), None);
    let (before, after) = window(1_400, 8_000_000);
    assert!(
        assess(&before, &after, budget(), false)
            .unwrap()
            .unwrap()
            .contains("outside CPU use")
    );
}

#[test]
fn actual_clock_tick_rate_converts_host_cpu_time() {
    let (before, after) = window(2_000, 8_000_000);
    let config = Budget {
        clock_ticks: 250,
        ..budget()
    };
    assert_eq!(assess(&before, &after, config, false).unwrap(), None);
}

#[test]
fn resetting_or_inconsistent_accounting_never_qualifies() {
    let (before, mut after) = window(800, 8_000_000);
    after.cpu[2] = before.cpu[2] - 1;
    assert!(assess(&before, &after, budget(), false).unwrap_err().contains("reset"));
    let (before, mut after) = window(800, 8_000_000);
    after.own_usec = before.own_usec - 1;
    assert!(assess(&before, &after, budget(), false).unwrap_err().contains("reset"));
    let (before, after) = window(100, 8_000_000);
    assert!(
        assess(&before, &after, budget(), false)
            .unwrap_err()
            .contains("inconsistent")
    );
    let (before, mut after) = window(0, 0);
    after.cpu = before.cpu;
    assert!(
        assess(&before, &after, budget(), false)
            .unwrap_err()
            .contains("did not advance")
    );
}

#[test]
fn own_cgroup_cpu_above_allocated_window_budget_is_inconsistent() {
    let (before, after) = window(1_000, 10_000_000);
    assert!(
        assess(&before, &after, budget(), false)
            .unwrap_err()
            .contains("inconsistent")
    );
}

#[test]
fn finite_cpu_quota_and_effective_count_both_bound_worker_usage() {
    assert_eq!(quota("800000 100000", 64).unwrap().0, 8.0);
    assert_eq!(quota("800000 100000", 2).unwrap().0, 2.0);
    assert_eq!(quota("50000 100000", 8).unwrap().0, 0.5);
    for value in [
        "",
        "max 100000",
        "800000",
        "800000 0",
        "0 100000",
        "NaN 100000",
        "800000 100000 extra",
    ] {
        assert!(quota(value, 8).is_err(), "{value}");
    }
    assert!(quota("800000 100000", 0).is_err());
}

#[test]
fn cpu_telemetry_parsers_reject_missing_duplicate_and_invalid_fields() {
    assert_eq!(
        cpu_stat("usage_usec 123\nuser_usec 100\nsystem_usec 23\n").unwrap(),
        123
    );
    for text in [
        "",
        "usage_usec NaN",
        "usage_usec -1",
        "usage_usec 1 extra",
        "usage_usec 1\nusage_usec 2",
    ] {
        assert!(cpu_stat(text).is_err());
    }
    assert_eq!(
        host_stat("cpu 1 2 3 4 5 6 7 8 9 10\ncpu0 0\ncpu1 0\nintr 0").unwrap(),
        ([1, 2, 3, 4, 5, 6, 7, 8], 2)
    );
    for text in [
        "",
        "cpu 1 2\ncpu0 0",
        "cpu 1 2 3 4 5 6 7 NaN\ncpu0 0",
        "cpu 1 2 3 4 5 6 7 8",
        "cpu 1 2 3 4 5 6 7 8\ncpu0 0\ncpu0 0",
    ] {
        assert!(host_stat(text).is_err());
    }
}

#[test]
fn invalid_sampling_budgets_and_short_windows_are_rejected() {
    let (before, after) = window(800, 8_000_000);
    for config in [
        Budget {
            allocated: f64::NAN,
            ..budget()
        },
        Budget {
            allocated: f64::INFINITY,
            ..budget()
        },
        Budget {
            allocated: 0.0,
            ..budget()
        },
        Budget {
            clock_ticks: 0,
            ..budget()
        },
        Budget {
            host_cpus: 0,
            ..budget()
        },
    ] {
        assert!(assess(&before, &after, config, false).is_err());
    }
    let mut short = after;
    short.at = before.at + Duration::from_millis(1);
    assert!(assess(&before, &short, budget(), false).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn cgroup_mount_resolution_uses_the_actual_membership_without_live_telemetry() {
    let mounts = "1 2 0:1 / /sys/fs/cgroup rw - cgroup2 cgroup rw";
    assert_eq!(
        current_cgroup("0::/worker\n", mounts).unwrap(),
        std::path::Path::new("/sys/fs/cgroup/worker")
    );
    let mounts = "1 2 0:1 /worker /private/cgroup rw - cgroup2 cgroup rw";
    assert_eq!(
        current_cgroup("0::/worker/job\n", mounts).unwrap(),
        std::path::Path::new("/private/cgroup/job")
    );
    assert!(current_cgroup("0::/../worker", mounts).is_err());
    assert!(current_cgroup("0::/other", mounts).is_err());
    assert!(mount_path(r"/invalid\777").is_err());
    assert_eq!(
        mount_path(r"/with\040space").unwrap(),
        std::path::Path::new("/with space")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_session_snapshot_accepts_unchanged_identity_and_budget() {
    use std::os::unix::fs::MetadataExt;
    let directory = tempfile::tempdir().unwrap();
    let cgroup = directory.path().join("leaf");
    std::fs::create_dir(&cgroup).unwrap();
    std::fs::write(cgroup.join("cgroup.type"), "domain\n").unwrap();
    std::fs::write(cgroup.join("cgroup.subtree_control"), "").unwrap();
    std::fs::write(cgroup.join("cgroup.procs"), format!("{}\n", std::process::id())).unwrap();
    let quota_text = "max 100000\n".to_owned();
    std::fs::write(cgroup.join("cpu.max"), &quota_text).unwrap();
    std::fs::write(cgroup.join("cpu.stat"), "usage_usec 100\n").unwrap();

    let metadata = std::fs::metadata(&cgroup).unwrap();
    let (cpu, host_cpus) = host_stat(&read("/proc/stat").unwrap()).unwrap();
    let session = LinuxSession {
        cgroup,
        membership: read("/proc/self/cgroup").unwrap(),
        inode: (metadata.dev(), metadata.ino()),
        boot: read("/proc/sys/kernel/random/boot_id").unwrap(),
        quota: quota_text,
        effective: std::thread::available_parallelism().unwrap().get(),
        budget: Budget {
            allocated: 8.0,
            period: Duration::from_millis(100),
            clock_ticks: 100,
            host_cpus,
        },
        previous: Snapshot {
            cpu,
            own_usec: 100,
            at: Instant::now(),
            read_span: Duration::ZERO,
        },
        invalid: None,
    };
    let snapshot = session.snapshot().unwrap();
    assert_eq!(snapshot.own_usec, 100);
}
