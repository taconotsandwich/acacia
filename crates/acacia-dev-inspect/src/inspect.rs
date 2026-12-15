#[cfg(unix)]
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicI32, Ordering},
};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use acacia_core::SoftwareAdapterPolicy;
use acacia_project::scaffold::{TemplatePreset, bundled_template_presets};
use wait_timeout::ChildExt;

mod project;
mod staging;

use staging::stage_inspection_project;

const INSPECT_TIMEOUT: Duration = Duration::from_secs(15);
const INSPECT_USAGE: &str =
    "just inspect [all|sample-core|sample-2d-minimal|sample-3d-minimal|sample-rust-minimal|sample-nostd-minimal]";

pub(super) fn inspect(args: Vec<String>, software_adapter_policy: SoftwareAdapterPolicy) -> Result<(), String> {
    let options = acacia_dev_support::SelectionOptions::parse("inspect", &args).map_err(|error| error.to_string())?;
    if options.help {
        print_inspect_help();
        return Ok(());
    }
    let presets = bundled_template_presets().map_err(|err| err.to_string())?;
    let ids = select_ids(&options.selection, &presets)?;
    let executable = std::env::current_exe().map_err(|err| err.to_string())?;
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let play_child = acacia_dev_fixtures::fixtures::PLAY_CHILD
        .build(&root)
        .map_err(|error| error.to_string())?;
    let import_fixture_worker = acacia_dev_fixtures::fixtures::IMPORT_WORKER
        .build(&root)
        .map_err(|error| error.to_string())?;
    let mut failures = Vec::new();

    for id in &ids {
        match inspect_sample(
            &executable,
            id,
            software_adapter_policy,
            &play_child,
            &import_fixture_worker,
        ) {
            Ok(()) => println!("PASS {id}"),
            Err(err) => {
                println!("FAIL {id}: {err}");
                failures.push(id.clone());
            }
        }
    }

    println!(
        "inspected {} sample(s): {} passed, {} failed",
        ids.len(),
        ids.len() - failures.len(),
        failures.len()
    );
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("sample inspection failed: {}", failures.join(", ")))
    }
}

fn print_inspect_help() {
    println!("{INSPECT_USAGE}");
    println!();
    println!("Stage and inspect canonical sample projects in isolated child processes.");
}

fn inspect_sample(
    executable: &Path,
    id: &str,
    software_adapter_policy: SoftwareAdapterPolicy,
    play_child: &Path,
    import_fixture_worker: &Path,
) -> Result<(), String> {
    let (_staging, project) = stage_inspection_project(id, software_adapter_policy)?;
    inspect_child(executable, id, &project, play_child, import_fixture_worker)
}

pub(super) fn inspect_one(args: Vec<String>) -> Result<(), String> {
    let [project] = args.as_slice() else {
        return Err("internal inspect child requires one project path".to_string());
    };
    project::inspect_project(Path::new(project))
}

fn select_ids(selector: &str, presets: &[TemplatePreset]) -> Result<Vec<String>, String> {
    if selector == "all" {
        return Ok(presets.iter().map(|preset| preset.id.clone()).collect());
    }
    if presets.iter().any(|preset| preset.id == selector) {
        Ok(vec![selector.to_string()])
    } else {
        Err(format!(
            "unknown sample '{selector}'; expected all, sample-core, sample-2d-minimal, sample-3d-minimal, sample-rust-minimal, or sample-nostd-minimal"
        ))
    }
}

fn inspect_child(
    executable: &Path,
    id: &str,
    project: &Path,
    play_child: &Path,
    import_fixture_worker: &Path,
) -> Result<(), String> {
    let signals = InspectionSignalScope::install()?;
    let mut command = Command::new(executable);
    command
        .arg("_inspect-one")
        .arg(project)
        .env("ACACIA_PLAY_CHILD_PATH", play_child)
        .env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", import_fixture_worker)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| format!("start inspector for {id}: {err}"))?;
    if let Err(err) = signals.activate(child.id()) {
        terminate_process_group(&mut child);
        let _ = child.wait();
        return Err(err);
    }

    let status = match child.wait_timeout(INSPECT_TIMEOUT) {
        Ok(Some(status)) => status,
        Ok(None) => {
            terminate_process_group(&mut child);
            let _ = child.wait();
            return Err(format!("timed out after {}s", INSPECT_TIMEOUT.as_secs()));
        }
        Err(err) => {
            terminate_process_group(&mut child);
            let _ = child.wait();
            return Err(format!("wait for inspector: {err}"));
        }
    };
    signals.clear();
    drop(signals);
    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());
    if status.success() {
        Ok(())
    } else {
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        Err(if detail.is_empty() {
            format!("child exited with {status}")
        } else {
            detail.to_string()
        })
    }
}

fn read_pipe(pipe: Option<impl Read>) -> String {
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let mut output = String::new();
    let _ = pipe.read_to_string(&mut output);
    output
}

fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);

        #[cfg(target_os = "linux")]
        {
            // SAFETY: `getpid` takes no arguments, reads no memory, and cannot fail.
            let parent_pid = unsafe { libc::getpid() };
            // SAFETY: The closure runs in the forked child before `exec`, so it may only use
            // async-signal-safe calls: it calls only `prctl`, `getppid`, and `_exit`, compares
            // against the copied `parent_pid`, and `last_os_error` just reads `errno` without
            // allocating. It captures nothing but that integer, so no parent memory or lock is
            // touched.
            unsafe {
                command.pre_exec(move || {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::getppid() != parent_pid {
                        libc::_exit(1);
                    }
                    Ok(())
                });
            }
        }
    }
}

fn terminate_process_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let process_group = -(child.id() as i32);
        // SAFETY: `kill` receives integers only. Every caller passes a child spawned through
        // `isolate_process_group` (`process_group(0)`) and not yet reaped (each call is followed by
        // `child.wait()`), so `-(child.id())` names that child's own process group, not a recycled
        // PID or the `-1` broadcast.
        unsafe {
            libc::kill(process_group, libc::SIGKILL);
        }
    }
    let _ = child.kill();
}

#[cfg(unix)]
static INSPECTION_SIGNAL_LOCK: Mutex<()> = Mutex::new(());
#[cfg(unix)]
static ACTIVE_INSPECTION_PROCESS_GROUP: AtomicI32 = AtomicI32::new(0);

struct InspectionSignalScope {
    #[cfg(unix)]
    previous: Vec<(libc::c_int, libc::sigaction)>,
    #[cfg(unix)]
    _lock: MutexGuard<'static, ()>,
}

impl InspectionSignalScope {
    fn install() -> Result<Self, String> {
        #[cfg(unix)]
        {
            let lock = INSPECTION_SIGNAL_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut scope = Self {
                previous: Vec::new(),
                _lock: lock,
            };
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                let previous = install_inspection_signal_handler(signal)?;
                scope.previous.push((signal, previous));
            }
            Ok(scope)
        }
        #[cfg(not(unix))]
        {
            Ok(Self {})
        }
    }

    fn activate(&self, process_id: u32) -> Result<(), String> {
        #[cfg(unix)]
        {
            let process_group =
                i32::try_from(process_id).map_err(|_| format!("inspector process id {process_id} exceeds pid_t"))?;
            ACTIVE_INSPECTION_PROCESS_GROUP.store(process_group, Ordering::SeqCst);
        }
        #[cfg(not(unix))]
        {
            let _ = process_id;
        }
        Ok(())
    }

    fn clear(&self) {
        #[cfg(unix)]
        ACTIVE_INSPECTION_PROCESS_GROUP.store(0, Ordering::SeqCst);
    }
}

impl Drop for InspectionSignalScope {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            self.clear();
            for (signal, previous) in self.previous.iter().rev() {
                // SAFETY: Each `previous` is the disposition `sigaction` reported for this same
                // `signal` when the scope installed its handler, borrowed from `self.previous` for
                // the call; a null old-action pointer is allowed and means nothing is written back.
                unsafe {
                    libc::sigaction(*signal, previous, std::ptr::null_mut());
                }
            }
        }
    }
}

#[cfg(unix)]
fn install_inspection_signal_handler(signal: libc::c_int) -> Result<libc::sigaction, String> {
    // SAFETY: `libc::sigaction` is a plain C struct of integers, a handler address, and a signal
    // mask, for which all-zero bytes are valid: `SIG_DFL`, no flags, and an empty mask.
    let mut action = unsafe { std::mem::zeroed::<libc::sigaction>() };
    action.sa_sigaction = inspection_signal_handler as *const () as usize;
    action.sa_flags = 0;
    // SAFETY: All-zero bytes are a valid `libc::sigaction` (default disposition, no flags, empty
    // mask), and on success `sigaction` overwrites this value with the previous disposition.
    let mut previous = unsafe { std::mem::zeroed::<libc::sigaction>() };
    // SAFETY: `sigemptyset` initializes the mask field of the live local `action` in place.
    // `sigaction` only reads `action` and writes `previous`, both stack values that outlive the
    // call; the handler is an `extern "C" fn(c_int)`, the signature required without `SA_SIGINFO`,
    // and every caller passes a catchable signal (`SIGINT`, `SIGTERM`, or `SIGHUP`).
    unsafe {
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigaction(signal, &action, &mut previous) == -1 {
            return Err(format!(
                "install inspector signal handler for {signal}: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(previous)
}

#[cfg(unix)]
extern "C" fn inspection_signal_handler(signal: libc::c_int) {
    let process_group = ACTIVE_INSPECTION_PROCESS_GROUP.load(Ordering::SeqCst);
    // SAFETY: Only async-signal-safe `kill` and `_exit` run here. A positive `process_group` is the
    // child PID that `activate` stored after spawning it as its own group leader, never `1`, so
    // `-process_group` signals exactly that group and never the `-1` broadcast.
    unsafe {
        if process_group > 0 {
            libc::kill(-process_group, libc::SIGKILL);
        }
        libc::_exit(128 + signal);
    }
}

#[cfg(test)]
#[path = "tests/inspect/mod.rs"]
mod tests;
