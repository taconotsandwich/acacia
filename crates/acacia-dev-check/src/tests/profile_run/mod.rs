use std::collections::HashMap;

use acacia_dev_support::host_telemetry::{GpuUsage, HostMemory, HostSnapshot, ProcessSample};

use super::{
    parse_interval, parse_shebang,
    sampler::{
        KeyPeaks, RustcUnit, SamplerState, SummaryInput, build_summary, extract_rustc_unit, is_sccache, parse_step_cpu,
        parse_workers, render_steps_tsv, render_summary_txt,
    },
};

fn host(mem_used: u64, mem_total: u64, disk: u64, load: Option<f64>, gpu: Option<GpuUsage>) -> HostSnapshot {
    HostSnapshot {
        memory: HostMemory {
            total_kib: mem_total,
            used_kib: mem_used,
        },
        disk_used_kib: disk,
        load_average_1m: load,
        gpu,
    }
}

fn proc(pid: u32, ppid: u32, rss_kib: u64, cpu_seconds: f64, command: &str) -> ProcessSample {
    ProcessSample {
        pid,
        ppid,
        rss_kib,
        cpu_seconds,
        command: command.to_string(),
        exe_name: acacia_dev_support::host_telemetry::exe_basename(command),
    }
}

#[test]
fn extracts_rustc_metadata_and_out_dir_across_formats() {
    assert_eq!(
        extract_rustc_unit("sccache rustc --crate-name demo -C metadata=a1 --out-dir /lane/deps"),
        Some(RustcUnit {
            metadata: "a1".into(),
            out_dir: "/lane/deps".into(),
        })
    );
    assert_eq!(
        extract_rustc_unit(r#""C:\sccache\sccache.exe" rustc -Cmetadata=b2 --out-dir="C:\lane with spaces\deps""#),
        Some(RustcUnit {
            metadata: "b2".into(),
            out_dir: r"C:\lane with spaces\deps".into(),
        })
    );
    assert_eq!(extract_rustc_unit("rustc --crate-name demo -C metadata=a1"), None);
    assert!(is_sccache("sccache"));
    assert!(is_sccache("sccache.exe"));
    assert!(!is_sccache("rustc"));
}

#[test]
fn correlates_out_of_tree_sccache_server_compiles_to_step_and_run() {
    let mut state = SamplerState::new(16_000_000, 1_000_000);
    let workers = HashMap::from([(200, "demo.step".to_string())]);
    let procs = vec![
        proc(100, 1, 1024, 0.1, "/bin/sh recipe"),
        proc(200, 100, 2048, 0.2, "/bin/sh worker"),
        proc(
            300,
            200,
            512,
            0.0,
            "sccache rustc --crate-name demo -C metadata=a1 --out-dir /lane/deps",
        ),
        proc(400, 1, 4096, 0.0, "sccache --server"),
        proc(
            401,
            400,
            8192,
            2.0,
            "rustc --crate-name demo -C metadata=a1 --out-dir /lane/deps",
        ),
        proc(
            402,
            400,
            8192,
            5.0,
            "rustc --crate-name other -C metadata=b2 --out-dir /lane/deps",
        ),
    ];
    let snapshot = host(
        4_000_000,
        16_000_000,
        1_024_000,
        Some(1.5),
        Some(GpuUsage {
            busy_percent: 25,
            memory_used_kib: 524_288,
        }),
    );

    let tick = state.tick(0.3, 0.25, 100, &procs, &snapshot, &workers);
    assert!(tick.sample_line.starts_with("0.3\t11776\t"), "{}", tick.sample_line);
    assert_eq!(tick.step_sample_lines.len(), 1);
    assert!(
        tick.step_sample_lines[0].starts_with("0.3\tdemo.step\t10752\t"),
        "{}",
        tick.step_sample_lines[0]
    );
    let run_peaks = &state.peaks["run"];
    assert!((run_peaks.compiled_seconds - 2.0).abs() < 1e-6);
    assert_eq!(run_peaks.peak_rss_kib, 11776);
    let step_peaks = &state.peaks["demo.step"];
    assert!((step_peaks.compiled_seconds - 2.0).abs() < 1e-6);
    assert_eq!(step_peaks.peak_rss_kib, 10752);
}

#[test]
fn builds_and_renders_steps_tsv_summary_txt_and_summary_json() {
    let mut state = SamplerState::new(16 * 1_048_576, 10 * 1_048_576);
    state.peaks.insert(
        "run".to_string(),
        KeyPeaks {
            peak_rss_kib: 2 * 1_048_576,
            peak_cores: 4.5,
            compiled_seconds: 3.0,
        },
    );
    state.peaks.insert(
        "fast.a".to_string(),
        KeyPeaks {
            peak_rss_kib: 256 * 1024,
            peak_cores: 1.5,
            compiled_seconds: 1.0,
        },
    );
    state.peaks.insert(
        "fast.b".to_string(),
        KeyPeaks {
            peak_rss_kib: 512 * 1024,
            peak_cores: 3.0,
            compiled_seconds: 2.0,
        },
    );
    state.host_mem_peak_kib = 8 * 1_048_576;
    state.disk_peak_kib = 12 * 1_048_576;
    state.samples = 4;

    let step_cpu = parse_step_cpu("fast.a\t2\t1.00\nfast.b\t4\t4.00\nfast.unseen\t0\t0.10\n");
    let summary = build_summary(SummaryInput {
        recipe: "check",
        exit_code: 0,
        interval_seconds: 0.25,
        wall_seconds: 10.0,
        exact_cpu_seconds: 5.0,
        disk_end_kib: 11 * 1_048_576,
        profile_dir: "/tmp/profile",
        state: &state,
        step_cpu: &step_cpu,
    });
    assert_eq!(summary.steps.len(), 3);
    assert_eq!(summary.steps[0].id, "fast.b");
    assert_eq!(summary.steps[1].id, "fast.a");
    assert_eq!(summary.steps[2].id, "fast.unseen");
    assert!(summary.load_average.is_none());
    assert!(summary.gpu.is_none());

    let tsv = render_steps_tsv(&summary.steps);
    let lines: Vec<&str> = tsv.lines().collect();
    assert_eq!(lines[0], "fast.b\t4\t6.0\t1.50\t3.00\t512");
    assert_eq!(lines[1], "fast.a\t2\t2.0\t1.00\t1.50\t256");
    assert_eq!(lines[2], "fast.unseen\t0\t0.1\t-\t-\t-");

    let txt = render_summary_txt(&summary, "0.25");
    assert!(txt.contains("profile: check, 10.0s wall, exit 0\n"), "{txt}");
    assert!(
        txt.contains("profile: load average not sampled on this host\n"),
        "{txt}"
    );
    assert!(txt.contains("profile: GPU use not sampled on this host\n"), "{txt}");
    assert!(txt.contains("sampled every 0.25s; files in /tmp/profile\n"), "{txt}");

    let json_val = serde_json::to_value(&summary).unwrap();
    assert_eq!(json_val["schema"], 1);
    assert_eq!(json_val["cpu"]["sccache_server_seconds"], 3.0);
    assert_eq!(json_val["steps"][0]["id"], "fast.b");
}

#[test]
fn parses_workers_interval_and_shebang() {
    let workers = parse_workers("1234\tfast.first\n5678\tfast.second\nbadline\n");
    assert_eq!(workers.get(&1234).map(String::as_str), Some("fast.first"));
    assert_eq!(workers.get(&5678).map(String::as_str), Some("fast.second"));

    assert_eq!(parse_interval(None).unwrap(), (0.25, "0.25".to_string()));
    assert_eq!(
        parse_interval(Some(std::ffi::OsStr::new("0.5"))).unwrap(),
        (0.5, "0.5".to_string())
    );
    assert!(parse_interval(Some(std::ffi::OsStr::new("0"))).is_err());
    assert!(parse_interval(Some(std::ffi::OsStr::new("-1"))).is_err());
    assert!(parse_interval(Some(std::ffi::OsStr::new("fast"))).is_err());

    assert_eq!(
        parse_shebang("#!/bin/sh -eu\n"),
        Some(("sh".into(), vec!["-eu".into()]))
    );
    assert_eq!(
        parse_shebang("#!/usr/bin/env bash\n"),
        Some(("bash".into(), Vec::new()))
    );
    assert_eq!(parse_shebang("echo hi\n"), None);
}
