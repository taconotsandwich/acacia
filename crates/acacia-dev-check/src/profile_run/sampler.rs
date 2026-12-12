//! Process-tree & host-telemetry sampling, sccache server correlation, and summary generation.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
};

use acacia_dev_support::host_telemetry::{HostSnapshot, ProcessSample};
use serde::Serialize;

/// Extracted Cargo compilation unit identity (`metadata=` hash and `--out-dir`).
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct RustcUnit {
    pub(crate) metadata: String,
    pub(crate) out_dir: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct KeyPeaks {
    pub(crate) peak_rss_kib: u64,
    pub(crate) peak_cores: f64,
    pub(crate) compiled_seconds: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct StepCpuRecord {
    pub(crate) id: String,
    pub(crate) wall_raw: String,
    pub(crate) wall_seconds: f64,
    pub(crate) exact_cpu_seconds: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct TickOutput {
    pub(crate) sample_line: String,
    pub(crate) step_sample_lines: Vec<String>,
}

/// Stateful sampler tracking per-PID CPU deltas, peak metrics, and host-wide aggregates.
#[derive(Debug)]
pub(crate) struct SamplerState {
    before_cpu: HashMap<u32, f64>,
    pub(crate) peaks: HashMap<String, KeyPeaks>,
    pub(crate) host_mem_total_kib: u64,
    pub(crate) host_mem_peak_kib: u64,
    pub(crate) disk_start_kib: u64,
    pub(crate) disk_peak_kib: u64,
    pub(crate) load_peak: f64,
    pub(crate) load_sum: f64,
    pub(crate) load_samples: usize,
    pub(crate) gpu_busy_peak: u32,
    pub(crate) gpu_busy_sum: u64,
    pub(crate) gpu_mem_peak_kib: u64,
    pub(crate) gpu_samples: usize,
    pub(crate) samples: usize,
}

impl SamplerState {
    pub(crate) fn new(host_mem_total_kib: u64, disk_start_kib: u64) -> Self {
        Self {
            before_cpu: HashMap::new(),
            peaks: HashMap::from([("run".to_string(), KeyPeaks::default())]),
            host_mem_total_kib,
            host_mem_peak_kib: 0,
            disk_start_kib,
            disk_peak_kib: disk_start_kib,
            load_peak: 0.0,
            load_sum: 0.0,
            load_samples: 0,
            gpu_busy_peak: 0,
            gpu_busy_sum: 0,
            gpu_mem_peak_kib: 0,
            gpu_samples: 0,
            samples: 0,
        }
    }

    /// Processes one sampling tick, attributing descendant and matched sccache server processes.
    pub(crate) fn tick(
        &mut self,
        elapsed_s: f64,
        dt_s: f64,
        child_pid: u32,
        processes: &[ProcessSample],
        host: &HostSnapshot,
        workers: &HashMap<u32, String>,
    ) -> TickOutput {
        let dt = if dt_s > 0.0 { dt_s } else { 0.25 };
        let by_pid: HashMap<u32, &ProcessSample> = processes.iter().map(|p| (p.pid, p)).collect();
        let mut asked: HashMap<RustcUnit, Option<String>> = HashMap::new();
        let mut attribution: Vec<(u32, bool, Option<String>, Option<u32>)> = Vec::with_capacity(processes.len());

        for proc in processes {
            let info = trace_process(proc.pid, child_pid, &by_pid, workers);
            if info.in_tree
                && is_sccache(&proc.exe_name)
                && let Some(unit) = extract_rustc_unit(&proc.command)
            {
                asked.entry(unit).or_insert_with(|| info.step.clone());
            }
            attribution.push((proc.pid, info.in_tree, info.step, info.compile_child));
        }

        let mut now_cpu: HashMap<u32, f64> = HashMap::new();
        let mut sum_rss: BTreeMap<String, u64> = BTreeMap::new();
        let mut sum_cpu: BTreeMap<String, f64> = BTreeMap::new();
        let mut compiled_step: HashMap<String, f64> = HashMap::new();

        for (pid, in_tree, mut step, compile_child) in attribution {
            let Some(proc) = by_pid.get(&pid) else {
                continue;
            };
            if !in_tree {
                let Some(compile_pid) = compile_child else {
                    continue;
                };
                let Some(compile_proc) = by_pid.get(&compile_pid) else {
                    continue;
                };
                let Some(unit) = extract_rustc_unit(&compile_proc.command) else {
                    continue;
                };
                let Some(client_step) = asked.get(&unit) else {
                    continue;
                };
                step = client_step.clone();
            }

            let prev = self.before_cpu.get(&pid).copied().unwrap_or(0.0);
            let used = (proc.cpu_seconds - prev).max(0.0);
            now_cpu.insert(pid, proc.cpu_seconds);
            *sum_rss.entry("run".to_string()).or_default() += proc.rss_kib;
            *sum_cpu.entry("run".to_string()).or_default() += used;
            if !in_tree {
                *compiled_step.entry("run".to_string()).or_default() += used;
            }
            if let Some(step_id) = step {
                *sum_rss.entry(step_id.clone()).or_default() += proc.rss_kib;
                *sum_cpu.entry(step_id.clone()).or_default() += used;
                if !in_tree {
                    *compiled_step.entry(step_id).or_default() += used;
                }
            }
        }

        self.before_cpu = now_cpu;
        self.record_host_metrics(host);

        let run_rss = sum_rss.get("run").copied().unwrap_or(0);
        let run_cores = sum_cpu.get("run").copied().unwrap_or(0.0) / dt;
        let load_str = host
            .load_average_1m
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let (gpu_busy_str, gpu_mem_str) = match host.gpu {
            Some(gpu) => (gpu.busy_percent.to_string(), gpu.memory_used_kib.to_string()),
            None => ("-".to_string(), "-".to_string()),
        };
        let sample_line = format!(
            "{elapsed_s:.1}\t{run_rss}\t{run_cores:.2}\t{}\t{}\t{load_str}\t{gpu_busy_str}\t{gpu_mem_str}\n",
            host.memory.used_kib, host.disk_used_kib,
        );

        let mut step_sample_lines = Vec::new();
        for (key, rss) in &sum_rss {
            let cores = sum_cpu.get(key).copied().unwrap_or(0.0) / dt;
            let compiled = compiled_step.get(key).copied().unwrap_or(0.0);
            let peak = self.peaks.entry(key.clone()).or_default();
            peak.peak_rss_kib = peak.peak_rss_kib.max(*rss);
            peak.peak_cores = peak.peak_cores.max(cores);
            peak.compiled_seconds += compiled;
            if key != "run" {
                step_sample_lines.push(format!("{elapsed_s:.1}\t{key}\t{rss}\t{cores:.2}\n"));
            }
        }

        TickOutput {
            sample_line,
            step_sample_lines,
        }
    }

    fn record_host_metrics(&mut self, host: &HostSnapshot) {
        self.samples += 1;
        self.host_mem_total_kib = self.host_mem_total_kib.max(host.memory.total_kib);
        self.host_mem_peak_kib = self.host_mem_peak_kib.max(host.memory.used_kib);
        if self.samples == 1 {
            self.disk_peak_kib = host.disk_used_kib;
        } else {
            self.disk_peak_kib = self.disk_peak_kib.max(host.disk_used_kib);
        }
        if let Some(load) = host.load_average_1m {
            self.load_peak = if self.load_samples == 0 {
                load
            } else {
                self.load_peak.max(load)
            };
            self.load_sum += load;
            self.load_samples += 1;
        }
        if let Some(gpu) = host.gpu {
            self.gpu_busy_peak = self.gpu_busy_peak.max(gpu.busy_percent);
            self.gpu_busy_sum += u64::from(gpu.busy_percent);
            self.gpu_mem_peak_kib = self.gpu_mem_peak_kib.max(gpu.memory_used_kib);
            self.gpu_samples += 1;
        }
    }
}

struct TraceResult {
    in_tree: bool,
    step: Option<String>,
    compile_child: Option<u32>,
}

fn trace_process(
    pid: u32,
    child_pid: u32,
    by_pid: &HashMap<u32, &ProcessSample>,
    workers: &HashMap<u32, String>,
) -> TraceResult {
    let mut current = pid;
    let mut below: Option<u32> = None;
    let mut step: Option<String> = None;
    let mut compile_child: Option<u32> = None;
    let mut in_tree = false;

    for _ in 0..256 {
        if current == 0 {
            break;
        }
        if step.is_none()
            && let Some(step_id) = workers.get(&current)
        {
            step = Some(step_id.clone());
        }
        if current == child_pid {
            in_tree = true;
            break;
        }
        if compile_child.is_none()
            && let Some(below_pid) = below
            && let (Some(curr_proc), Some(below_proc)) = (by_pid.get(&current), by_pid.get(&below_pid))
            && is_sccache(&curr_proc.exe_name)
            && !is_sccache(&below_proc.exe_name)
        {
            compile_child = Some(below_pid);
        }
        let Some(proc) = by_pid.get(&current) else {
            break;
        };
        if proc.ppid == current {
            break;
        }
        below = Some(current);
        current = proc.ppid;
    }

    TraceResult {
        in_tree,
        step,
        compile_child,
    }
}

pub(crate) fn is_sccache(exe_name: &str) -> bool {
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);
    stem.eq_ignore_ascii_case("sccache")
}

/// Extracts `(metadata_hash, out_dir)` from a rustc or sccache-wrapped rustc command line.
pub(crate) fn extract_rustc_unit(command: &str) -> Option<RustcUnit> {
    let tokens = split_command_tokens(command);
    let mut metadata: Option<String> = None;
    let mut out_dir: Option<String> = None;
    let mut index = 0;

    while index < tokens.len() {
        let token = &tokens[index];
        if metadata.is_none()
            && let Some(pos) = token.find("metadata=")
        {
            let value = &token[pos + "metadata=".len()..];
            if !value.is_empty() {
                metadata = Some(value.to_string());
            }
        }
        if out_dir.is_none() {
            if let Some(value) = token.strip_prefix("--out-dir=") {
                if !value.is_empty() {
                    out_dir = Some(value.to_string());
                }
            } else if token == "--out-dir"
                && let Some(next) = tokens.get(index + 1)
                && !next.is_empty()
            {
                out_dir = Some(next.clone());
                index += 1;
            }
        }
        index += 1;
    }

    Some(RustcUnit {
        metadata: metadata?,
        out_dir: out_dir?,
    })
}

fn split_command_tokens(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;

    for ch in command.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                in_token = true;
            }
            None if ch.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            None => {
                current.push(ch);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

pub(crate) fn parse_workers(content: &str) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let Some((pid_str, step_id)) = line.split_once('\t') else {
            continue;
        };
        if let Ok(pid) = pid_str.trim().parse::<u32>()
            && !step_id.is_empty()
        {
            map.insert(pid, step_id.to_string());
        }
    }
    map
}

pub(crate) fn parse_step_cpu(content: &str) -> Vec<StepCpuRecord> {
    let mut records = Vec::new();
    for line in content.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let Ok(wall_seconds) = parts[1].trim().parse::<f64>() else {
            continue;
        };
        let Ok(exact_cpu_seconds) = parts[2].trim().parse::<f64>() else {
            continue;
        };
        records.push(StepCpuRecord {
            id: parts[0].to_string(),
            wall_raw: parts[1].trim().to_string(),
            wall_seconds,
            exact_cpu_seconds,
        });
    }
    records
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct StepSummary {
    pub(crate) id: String,
    pub(crate) wall_seconds: f64,
    pub(crate) cpu_seconds: f64,
    pub(crate) sccache_server_seconds: f64,
    pub(crate) average_cores: Option<f64>,
    pub(crate) peak_cores: Option<f64>,
    pub(crate) peak_rss_kib: Option<u64>,
    pub(crate) peak_rss_mib: Option<u64>,
    #[serde(skip)]
    pub(crate) wall_raw: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct CpuSummary {
    pub(crate) total_seconds: f64,
    pub(crate) exact_seconds: f64,
    pub(crate) sccache_server_seconds: f64,
    pub(crate) average_cores: f64,
    pub(crate) peak_cores: f64,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct MemorySummary {
    pub(crate) peak_rss_kib: u64,
    pub(crate) host_in_use_peak_kib: u64,
    pub(crate) host_total_kib: u64,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct DiskSummary {
    pub(crate) start_used_kib: u64,
    pub(crate) peak_used_kib: u64,
    pub(crate) end_used_kib: u64,
    pub(crate) peak_delta_kib: i64,
    pub(crate) end_delta_kib: i64,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct LoadAverageSummary {
    pub(crate) peak: f64,
    pub(crate) mean: f64,
    pub(crate) samples: usize,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct GpuSummary {
    pub(crate) busy_peak_percent: u32,
    pub(crate) busy_mean_percent: f64,
    pub(crate) memory_used_peak_kib: u64,
    pub(crate) samples: usize,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ProfileSummary {
    pub(crate) schema: u32,
    pub(crate) recipe: String,
    pub(crate) exit_code: i32,
    pub(crate) interval_seconds: f64,
    pub(crate) wall_seconds: f64,
    pub(crate) samples: usize,
    pub(crate) cpu: CpuSummary,
    pub(crate) memory: MemorySummary,
    pub(crate) disk: DiskSummary,
    pub(crate) load_average: Option<LoadAverageSummary>,
    pub(crate) gpu: Option<GpuSummary>,
    pub(crate) steps: Vec<StepSummary>,
    pub(crate) profile_dir: String,
}

pub(crate) struct SummaryInput<'a> {
    pub(crate) recipe: &'a str,
    pub(crate) exit_code: i32,
    pub(crate) interval_seconds: f64,
    pub(crate) wall_seconds: f64,
    pub(crate) exact_cpu_seconds: f64,
    pub(crate) disk_end_kib: u64,
    pub(crate) profile_dir: &'a str,
    pub(crate) state: &'a SamplerState,
    pub(crate) step_cpu: &'a [StepCpuRecord],
}

const PROFILE_SUMMARY_SCHEMA: u32 = 0;

pub(crate) fn build_summary(input: SummaryInput<'_>) -> ProfileSummary {
    let SummaryInput {
        recipe,
        exit_code,
        interval_seconds,
        wall_seconds,
        exact_cpu_seconds,
        disk_end_kib,
        profile_dir,
        state,
        step_cpu,
    } = input;
    let run_peaks = state.peaks.get("run").cloned().unwrap_or_default();
    let total_cpu = exact_cpu_seconds + run_peaks.compiled_seconds;
    let avg_cores = if wall_seconds > 0.0 {
        total_cpu / wall_seconds
    } else {
        0.0
    };

    let peak_used_kib = if state.samples > 0 {
        state.disk_peak_kib.max(disk_end_kib)
    } else {
        disk_end_kib
    };
    let end_delta_kib = disk_end_kib as i64 - state.disk_start_kib as i64;
    let peak_delta_kib = (peak_used_kib as i64 - state.disk_start_kib as i64).max(end_delta_kib);

    let load_average = (state.load_samples > 0).then_some(LoadAverageSummary {
        peak: state.load_peak,
        mean: state.load_sum / state.load_samples as f64,
        samples: state.load_samples,
    });
    let gpu = (state.gpu_samples > 0).then_some(GpuSummary {
        busy_peak_percent: state.gpu_busy_peak,
        busy_mean_percent: state.gpu_busy_sum as f64 / state.gpu_samples as f64,
        memory_used_peak_kib: state.gpu_mem_peak_kib,
        samples: state.gpu_samples,
    });

    let mut steps = step_cpu
        .iter()
        .map(|record| {
            let peak = state.peaks.get(&record.id);
            let compiled = peak.map_or(0.0, |p| p.compiled_seconds);
            let cpu = record.exact_cpu_seconds + compiled;
            let avg = (record.wall_seconds > 0.0).then_some(cpu / record.wall_seconds);
            let peak_cores = peak.map(|p| p.peak_cores);
            let peak_rss_kib = peak.map(|p| p.peak_rss_kib);
            let peak_rss_mib = peak_rss_kib.map(|kib| (kib as f64 / 1024.0).round() as u64);
            StepSummary {
                id: record.id.clone(),
                wall_seconds: record.wall_seconds,
                cpu_seconds: cpu,
                sccache_server_seconds: compiled,
                average_cores: avg,
                peak_cores,
                peak_rss_kib,
                peak_rss_mib,
                wall_raw: record.wall_raw.clone(),
            }
        })
        .collect::<Vec<_>>();
    steps.sort_by(|left, right| {
        let right_mib = right.peak_rss_mib.unwrap_or(0);
        let left_mib = left.peak_rss_mib.unwrap_or(0);
        right_mib.cmp(&left_mib).then_with(|| left.id.cmp(&right.id))
    });

    ProfileSummary {
        schema: PROFILE_SUMMARY_SCHEMA,
        recipe: recipe.to_string(),
        exit_code,
        interval_seconds,
        wall_seconds,
        samples: state.samples,
        cpu: CpuSummary {
            total_seconds: total_cpu,
            exact_seconds: exact_cpu_seconds,
            sccache_server_seconds: run_peaks.compiled_seconds,
            average_cores: avg_cores,
            peak_cores: run_peaks.peak_cores,
        },
        memory: MemorySummary {
            peak_rss_kib: run_peaks.peak_rss_kib,
            host_in_use_peak_kib: state.host_mem_peak_kib,
            host_total_kib: state.host_mem_total_kib,
        },
        disk: DiskSummary {
            start_used_kib: state.disk_start_kib,
            peak_used_kib,
            end_used_kib: disk_end_kib,
            peak_delta_kib,
            end_delta_kib,
        },
        load_average,
        gpu,
        steps,
        profile_dir: profile_dir.to_string(),
    }
}

pub(crate) fn render_steps_tsv(steps: &[StepSummary]) -> String {
    let mut out = String::new();
    for step in steps {
        let avg = step
            .average_cores
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let peak_cores = step
            .peak_cores
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let peak_mib = step
            .peak_rss_mib
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string());
        let _ = writeln!(
            out,
            "{}\t{}\t{:.1}\t{avg}\t{peak_cores}\t{peak_mib}",
            step.id, step.wall_raw, step.cpu_seconds
        );
    }
    out
}

pub(crate) fn render_summary_txt(summary: &ProfileSummary, interval_display: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "profile: {}, {:.1}s wall, exit {}",
        summary.recipe, summary.wall_seconds, summary.exit_code
    );
    let _ = writeln!(
        out,
        "profile: CPU {:.0}s ({:.1} cores average, {:.1} peak), {:.0}s of it sampled from sccache server compiles",
        summary.cpu.total_seconds,
        summary.cpu.average_cores,
        summary.cpu.peak_cores,
        summary.cpu.sccache_server_seconds
    );
    let _ = writeln!(
        out,
        "profile: memory peak {} RSS; host in use peak {} of {}",
        format_gib(summary.memory.peak_rss_kib as f64),
        format_gib(summary.memory.host_in_use_peak_kib as f64),
        format_gib(summary.memory.host_total_kib as f64)
    );
    let _ = writeln!(
        out,
        "profile: disk peak {} over the start, {} at the end",
        format_gib(summary.disk.peak_delta_kib as f64),
        format_gib(summary.disk.end_delta_kib as f64)
    );
    match &summary.load_average {
        Some(load) => {
            let _ = writeln!(
                out,
                "profile: load average peak {:.1}, mean {:.1} over {} samples",
                load.peak, load.mean, load.samples
            );
        }
        None => {
            let _ = writeln!(out, "profile: load average not sampled on this host");
        }
    }
    match &summary.gpu {
        Some(gpu) => {
            let _ = writeln!(
                out,
                "profile: GPU busy peak {}%, mean {:.0}%; GPU memory in use peak {}",
                gpu.busy_peak_percent,
                gpu.busy_mean_percent,
                format_gib(gpu.memory_used_peak_kib as f64)
            );
        }
        None => {
            let _ = writeln!(out, "profile: GPU use not sampled on this host");
        }
    }
    if !summary.steps.is_empty() {
        let _ = writeln!(
            out,
            "profile: steps by peak RSS (MiB, CPU s, average and peak cores, wall s):"
        );
        for step in summary.steps.iter().take(10) {
            let mib = step
                .peak_rss_mib
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string());
            let avg = step
                .average_cores
                .map(|v| format!("{v:.2}"))
                .unwrap_or_else(|| "-".to_string());
            let peak_c = step
                .peak_cores
                .map(|v| format!("{v:.2}"))
                .unwrap_or_else(|| "-".to_string());
            let _ = writeln!(
                out,
                "  {:>8}  {:>8}  {:>5}  {:>5}  {:>6}  {}",
                mib,
                format!("{:.1}", step.cpu_seconds),
                avg,
                peak_c,
                step.wall_raw,
                step.id
            );
        }
    }
    let _ = writeln!(
        out,
        "profile: RSS and server compiles are sampled every {interval_display}s; files in {}",
        summary.profile_dir
    );
    out
}

fn format_gib(kib: f64) -> String {
    let v = kib / 1_048_576.0;
    let clamped = if v > -0.05 && v < 0.05 { 0.0 } else { v };
    format!("{clamped:.1} GiB")
}
