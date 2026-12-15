//! Cross-platform `--profile` runner subcommand for `acacia-dev-check`.

use std::{
    env,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use acacia_dev_support::{
    cargo_target::configured_target_dir,
    host_telemetry::{
        GpuSamplerState, disk_used_kib, host_memory, install_sigint_flag, sample_host,
        sample_processes_with_profile_dir, spawn_and_wait_with_cpu_seconds,
    },
    workspace_root,
};

mod sampler;
use sampler::{
    SamplerState, SummaryInput, build_summary, parse_step_cpu, parse_workers, render_steps_tsv, render_summary_txt,
};

const DEFAULT_INTERVAL_TEXT: &str = "0.25";
const DEFAULT_INTERVAL_SECS: f64 = 0.25;

struct ParsedArgs {
    help: bool,
    root: Option<PathBuf>,
    recipe: String,
    script: PathBuf,
    script_args: Vec<String>,
}

/// Entrypoint for `acacia-dev-check profile-run [--root <dir>] <recipe> <script> [args...]`.
pub(crate) fn run(args: Vec<String>) -> ExitCode {
    match execute(args) {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(message) => {
            eprintln!("profile: {message}");
            ExitCode::from(2)
        }
    }
}

fn execute(args: Vec<String>) -> Result<i32, String> {
    let parsed = parse_args(&args)?;
    if parsed.help {
        print_help();
        return Ok(0);
    }

    let root = match parsed.root {
        Some(path) => path,
        None => workspace_root().or_else(|_| env::current_dir().map_err(|error| error.to_string()))?,
    };
    let configured_target = env::var_os("CARGO_TARGET_DIR").filter(|value| !value.is_empty());
    let target = configured_target_dir(&root, configured_target.as_deref());
    let (interval_secs, interval_display) = parse_interval(env::var_os("ACACIA_PROFILE_INTERVAL").as_deref())?;

    let dir_name = format!("{}-{}-{}", timestamp_slug(), parsed.recipe, std::process::id());
    let raw_dir = target.join("acacia-dev/profile").join(dir_name);
    fs::create_dir_all(&raw_dir).map_err(|error| format!("cannot create {}: {error}", raw_dir.display()))?;
    let dir =
        dunce::canonicalize(&raw_dir).map_err(|error| format!("cannot canonicalize {}: {error}", raw_dir.display()))?;

    for file in ["workers", "step-cpu", "samples.tsv", "step-samples.tsv"] {
        File::create(dir.join(file)).map_err(|error| format!("cannot create {}/{file}: {error}", dir.display()))?;
    }

    let mem_total = host_memory().map_err(|error| error.to_string())?.total_kib;
    let disk0 = disk_used_kib(&target).map_err(|error| error.to_string())?;
    let interrupted = Arc::new(AtomicBool::new(false));
    install_sigint_flag(Arc::clone(&interrupted)).map_err(|error| error.to_string())?;

    let sampler_state = Arc::new(Mutex::new(SamplerState::new(mem_total, disk0)));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let child_pid = Arc::new(AtomicU32::new(0));

    let sampler_handle = spawn_sampler_thread(
        dir.clone(),
        target.clone(),
        interval_secs,
        Arc::clone(&child_pid),
        Arc::clone(&stop_flag),
        Arc::clone(&sampler_state),
    );

    let mut command = build_script_command(&parsed.script, &parsed.script_args, &dir)?;
    let started = Instant::now();
    let wait_result = spawn_and_wait_with_cpu_seconds(&mut command, &child_pid, &interrupted);
    let wall_seconds = started.elapsed().as_secs_f64();

    stop_flag.store(true, Ordering::Release);
    if let Err(panic) = sampler_handle.join() {
        eprintln!("profile: sampler thread panicked: {panic:?}");
    }

    let wait_result = wait_result.map_err(|error| error.to_string())?;
    let mut exit_code = exit_status_code(&wait_result.status);
    if interrupted.load(Ordering::SeqCst) && exit_code == 0 {
        exit_code = 130;
    }
    let disk1 = disk_used_kib(&target).unwrap_or(disk0);
    let step_cpu_text = fs::read_to_string(dir.join("step-cpu")).unwrap_or_default();
    let step_cpu = parse_step_cpu(&step_cpu_text);

    let state = sampler_state
        .lock()
        .map_err(|_| "sampler state lock poisoned".to_string())?;
    let dir_display = dir.display().to_string();
    let summary = build_summary(SummaryInput {
        recipe: &parsed.recipe,
        exit_code,
        interval_seconds: interval_secs,
        wall_seconds,
        exact_cpu_seconds: wait_result.cpu_seconds,
        disk_end_kib: disk1,
        profile_dir: &dir_display,
        state: &state,
        step_cpu: &step_cpu,
    });

    let steps_tsv = render_steps_tsv(&summary.steps);
    fs::write(dir.join("steps.tsv"), steps_tsv)
        .map_err(|error| format!("write {}/steps.tsv: {error}", dir.display()))?;

    let summary_txt = render_summary_txt(&summary, &interval_display);
    fs::write(dir.join("summary.txt"), &summary_txt)
        .map_err(|error| format!("write {}/summary.txt: {error}", dir.display()))?;

    let summary_json =
        serde_json::to_string_pretty(&summary).map_err(|error| format!("serialize summary.json: {error}"))?;
    fs::write(dir.join("summary.json"), format!("{summary_json}\n"))
        .map_err(|error| format!("write {}/summary.json: {error}", dir.display()))?;

    eprint!("{summary_txt}");
    Ok(exit_code)
}

fn spawn_sampler_thread(
    dir: PathBuf,
    target: PathBuf,
    interval_secs: f64,
    child_pid: Arc<AtomicU32>,
    stop_flag: Arc<AtomicBool>,
    sampler_state: Arc<Mutex<SamplerState>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        while child_pid.load(Ordering::Acquire) == 0 && !stop_flag.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(2));
        }
        let pid = child_pid.load(Ordering::Acquire);
        if pid == 0 {
            return;
        }
        let start = Instant::now();
        let mut last: Option<Instant> = None;
        let mut gpu_state = GpuSamplerState::default();
        let interval = Duration::from_secs_f64(interval_secs);

        while !stop_flag.load(Ordering::Acquire) {
            let now = Instant::now();
            let elapsed = now.duration_since(start).as_secs_f64();
            let dt = last
                .map(|prev| now.duration_since(prev).as_secs_f64())
                .filter(|d| *d > 0.0)
                .unwrap_or(interval_secs);
            last = Some(now);

            if let (Ok(procs), Ok(host)) = (
                sample_processes_with_profile_dir(Some(&dir)),
                sample_host(&target, &mut gpu_state),
            ) {
                let workers_text = fs::read_to_string(dir.join("workers")).unwrap_or_default();
                let workers = parse_workers(&workers_text);
                if let Ok(mut state) = sampler_state.lock() {
                    let tick = state.tick(elapsed, dt, pid, &procs, &host, &workers);
                    append_line(&dir.join("samples.tsv"), &tick.sample_line);
                    for line in &tick.step_sample_lines {
                        append_line(&dir.join("step-samples.tsv"), line);
                    }
                }
            }

            sleep_interruptible(interval, &stop_flag);
        }
    })
}

fn append_line(path: &Path, content: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(content.as_bytes());
        let _ = file.flush();
    }
}

fn sleep_interruptible(duration: Duration, stop_flag: &AtomicBool) {
    let deadline = Instant::now() + duration;
    let slice = Duration::from_millis(25);
    while !stop_flag.load(Ordering::Acquire) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        thread::sleep(slice.min(deadline - now));
    }
}

fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    let mut index = 0;
    let mut root: Option<PathBuf> = None;

    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--" => {
                index += 1;
            }
            "--help" | "-h" => {
                return Ok(ParsedArgs {
                    help: true,
                    root: None,
                    recipe: String::new(),
                    script: PathBuf::new(),
                    script_args: Vec::new(),
                });
            }
            "--root" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "missing path after --root".to_string())?;
                root = Some(PathBuf::from(value));
                index += 2;
            }
            _ if arg.starts_with("--root=") => {
                root = Some(PathBuf::from(&arg["--root=".len()..]));
                index += 1;
            }
            _ => break,
        }
    }

    let Some(recipe) = args.get(index).cloned() else {
        return Err("usage: profile <recipe> <script> [argument...]".to_string());
    };
    let Some(script) = args.get(index + 1).map(PathBuf::from) else {
        return Err("usage: profile <recipe> <script> [argument...]".to_string());
    };
    let script_args = args[index + 2..]
        .iter()
        .filter(|arg| arg.as_str() != "--profile")
        .cloned()
        .collect();

    Ok(ParsedArgs {
        help: false,
        root,
        recipe,
        script,
        script_args,
    })
}

fn print_help() {
    println!("Usage: just <recipe> [ARGS...] --profile");
    println!();
    println!("Internal runner: acacia-dev-check profile-run [--root <dir>] <recipe> <script> [args...]");
    println!();
    println!("  -h, --help  Show this help");
}

pub(crate) fn parse_interval(value: Option<&OsStr>) -> Result<(f64, String), String> {
    let Some(raw) = value.filter(|v| !v.is_empty()) else {
        return Ok((DEFAULT_INTERVAL_SECS, DEFAULT_INTERVAL_TEXT.to_string()));
    };
    let text = raw
        .to_str()
        .ok_or_else(|| format!("ACACIA_PROFILE_INTERVAL is not valid UTF-8: {raw:?}"))?
        .trim();
    let parsed = text
        .parse::<f64>()
        .map_err(|_| format!("ACACIA_PROFILE_INTERVAL must be a positive number, got {text:?}"))?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(format!(
            "ACACIA_PROFILE_INTERVAL must be a positive number, got {text:?}"
        ));
    }
    Ok((parsed, text.to_string()))
}

fn build_script_command(script: &Path, args: &[String], profile_dir: &Path) -> Result<Command, String> {
    let mut command = make_executable_command(script, args)?;
    command
        .env("ACACIA_PROFILE", profile_dir)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    Ok(command)
}

#[cfg(unix)]
fn make_executable_command(script: &Path, args: &[String]) -> Result<Command, String> {
    let mut command = Command::new(script);
    command.args(args);
    Ok(command)
}

#[cfg(windows)]
fn make_executable_command(script: &Path, args: &[String]) -> Result<Command, String> {
    if let Some((interpreter, interp_args)) = shebang_command(script) {
        let mut command = Command::new(interpreter);
        command.args(interp_args).arg(script).args(args);
        Ok(command)
    } else {
        let mut command = Command::new(script);
        command.args(args);
        Ok(command)
    }
}

#[cfg(any(windows, test))]
pub(crate) fn parse_shebang(first_line: &str) -> Option<(String, Vec<String>)> {
    let line = first_line.strip_prefix("#!")?.trim();
    let mut parts = line.split_whitespace();
    let interp = parts.next()?;
    let rest: Vec<String> = parts.map(ToOwned::to_owned).collect();
    if interp == "/usr/bin/env" || interp == "env" {
        let mut iter = rest.into_iter();
        let prog = iter.next()?;
        let base = prog.rsplit(['/', '\\']).next().unwrap_or(&prog).to_string();
        return Some((base, iter.collect()));
    }
    let base = interp.rsplit(['/', '\\']).next().unwrap_or(interp).to_string();
    Some((base, rest))
}

#[cfg(windows)]
fn shebang_command(script: &Path) -> Option<(String, Vec<String>)> {
    use std::io::{BufRead, BufReader};
    let file = File::open(script).ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    parse_shebang(&line)
}

fn exit_status_code(status: &std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

fn timestamp_slug() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

#[cfg(test)]
#[path = "../tests/profile_run/mod.rs"]
mod tests;
