use std::{
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use super::{GpuSamplerState, GpuUsage, HostMemory, exe_basename, parsers};

#[test]
fn exe_basename_handles_unix_windows_and_quoted_paths() {
    assert_eq!(exe_basename("/usr/bin/sccache rustc --version"), "sccache");
    assert_eq!(
        exe_basename(r#""C:\Program Files\sccache\sccache.exe" rustc -C metadata=a1"#),
        "sccache.exe"
    );
    assert_eq!(exe_basename("sccache --server"), "sccache");
    assert_eq!(exe_basename("   "), "");
}

#[test]
fn parses_linux_proc_files_including_comm_with_spaces_and_parens() {
    let stat = "4210 (Web Content (1)) S 4200 4200 4200 0 -1 4194304 100 0 0 0 150 50 0 0 20 0 1 0 1000 0 0";
    let (ppid, cpu, comm) = parsers::parse_proc_stat(stat, 100.0).unwrap();
    assert_eq!(ppid, 4200);
    assert!((cpu - 2.0).abs() < 1e-6);
    assert_eq!(comm, "Web Content (1)");

    assert_eq!(parsers::parse_proc_statm_kib("1024 256 128 1 0 1 0", 4096), Some(1024));
    assert_eq!(
        parsers::parse_proc_cmdline(b"rustc\0-C\0metadata=a1\0"),
        Some("rustc -C metadata=a1".to_string())
    );
    assert_eq!(parsers::parse_proc_cmdline(b""), None);

    let meminfo = "MemTotal:       16384000 kB\nMemFree:         2000000 kB\nMemAvailable:   10384000 kB\n";
    assert_eq!(
        parsers::parse_proc_meminfo(meminfo),
        Some(HostMemory {
            total_kib: 16_384_000,
            used_kib: 6_000_000,
        })
    );
    assert_eq!(parsers::parse_proc_loadavg("1.42 1.10 0.95 2/412 9812\n"), Some(1.42));
}

#[test]
fn parses_macos_ps_vm_stat_sysctl_df_and_ioreg() {
    let ps = "  123     1  4096   00:02.50 /bin/bash profile\n  124   123  8192 1-01:02:03 rustc -C metadata=a1\n";
    let samples = parsers::parse_ps_output(ps);
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0].pid, 123);
    assert_eq!(samples[0].ppid, 1);
    assert_eq!(samples[0].rss_kib, 4096);
    assert!((samples[0].cpu_seconds - 2.5).abs() < 1e-6);
    assert_eq!(samples[0].exe_name, "bash");
    assert_eq!(samples[1].pid, 124);
    assert!((samples[1].cpu_seconds - (86400.0 + 3600.0 + 120.0 + 3.0)).abs() < 1e-6);
    assert_eq!(samples[1].exe_name, "rustc");

    let vm_stat = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               1000.
Pages active:                             2000.
Pages inactive:                            500.
Pages wired down:                         1000.
Pages occupied by compressor:             1000.
";
    assert_eq!(parsers::parse_vm_stat(vm_stat), Some(4000 * 16));
    assert_eq!(parsers::parse_sysctl_loadavg("{ 2.31 2.10 1.98 }\n"), Some(2.31));
    let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s5 1000 400 600 40% /\n";
    assert_eq!(parsers::parse_df_pk(df), Some(400));

    let ioreg = concat!(
        r#"  "PerformanceStatistics" = {"Device Utilization %"=25,"In use system memory"=10485760}"#,
        "\n",
        r#"  "PerformanceStatistics" = {"Device Utilization %"=60,"In use system memory"=20971520}"#,
    );
    assert_eq!(
        parsers::parse_ioreg_io_accelerator(ioreg),
        Some(GpuUsage {
            busy_percent: 60,
            memory_used_kib: 30_720,
        })
    );
}

#[test]
fn parses_nvidia_smi_output() {
    let output = "12, 1024\n85, 2048\n";
    assert_eq!(
        parsers::parse_nvidia_smi(output),
        Some(GpuUsage {
            busy_percent: 85,
            memory_used_kib: 3072 * 1024,
        })
    );
    assert_eq!(parsers::parse_nvidia_smi("[N/A], [N/A]\n"), None);
}

#[test]
fn live_host_telemetry_and_child_wait_succeed() {
    let procs = super::sample_processes().unwrap();
    let me = std::process::id();
    assert!(procs.iter().any(|p| p.pid == me), "current process missing from sample");

    let snapshot = super::sample_host(Path::new("."), &mut GpuSamplerState::default()).unwrap();
    assert!(snapshot.memory.total_kib > 0);
    assert!(snapshot.memory.used_kib > 0);
    assert!(snapshot.disk_used_kib > 0);
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert!(snapshot.load_average_1m.is_some());
    }

    let child_pid = AtomicU32::new(0);
    let interrupted = Arc::new(AtomicBool::new(false));
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "exit 0"]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", "exit 0"]);
        c
    };
    let result = super::spawn_and_wait_with_cpu_seconds(&mut cmd, &child_pid, &interrupted).unwrap();
    assert!(result.status.success());
    assert!(child_pid.load(Ordering::Acquire) > 0);
    assert!(result.cpu_seconds >= 0.0);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_drm_sysfs_reads_amdgpu_and_intel_rc6_and_vram() {
    let dir = tempfile::tempdir().unwrap();
    let card0 = dir.path().join("card0/device");
    std::fs::create_dir_all(&card0).unwrap();
    std::fs::write(card0.join("gpu_busy_percent"), "42\n").unwrap();
    std::fs::write(card0.join("mem_info_vram_used"), "10485760\n").unwrap();

    let card1 = dir.path().join("card1");
    let gt0 = card1.join("gt/gt0");
    let tile_vram = card1.join("device/tile0/memory/vram0");
    std::fs::create_dir_all(&gt0).unwrap();
    std::fs::create_dir_all(&tile_vram).unwrap();
    std::fs::write(gt0.join("rc6_residency_ms"), "1000\n").unwrap();
    std::fs::write(tile_vram.join("used_bytes"), "2097152\n").unwrap();

    let mut state = GpuSamplerState::default();
    let first = super::unix::sample_linux_drm_sysfs(dir.path(), &mut state).unwrap();
    assert_eq!(first.busy_percent, 42);
    assert_eq!(first.memory_used_kib, 10240 + 2048);

    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(gt0.join("rc6_residency_ms"), "1000\n").unwrap();
    let second = super::unix::sample_linux_drm_sysfs(dir.path(), &mut state).unwrap();
    assert_eq!(second.busy_percent, 100);
    assert_eq!(second.memory_used_kib, 10240 + 2048);
}
