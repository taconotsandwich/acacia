#[cfg(unix)]
use std::sync::{
    atomic::{AtomicI32, Ordering},
    Mutex, MutexGuard,
};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use acacia_project::{
    manifest::GraphicsSoftwareAdapterPolicy,
    scaffold::{bundled_template_presets, TemplatePreset},
};
use wait_timeout::ChildExt;

mod staging;

use staging::stage_inspection_project;

const INSPECT_TIMEOUT: Duration = Duration::from_secs(15);
const INSPECT_USAGE: &str =
    "just inspect [all|core|2d-minimal|3d-minimal|rust-minimal|nostd-minimal]";

#[derive(Debug, Eq, PartialEq)]
enum InspectRequest {
    Help,
    Run(String),
}

pub(super) fn inspect(
    args: Vec<String>,
    software_adapter_policy: GraphicsSoftwareAdapterPolicy,
    import_fixture_worker: Option<&Path>,
) -> Result<(), String> {
    let selector = match parse_inspect_request(&args)? {
        InspectRequest::Help => {
            print_inspect_help();
            return Ok(());
        }
        InspectRequest::Run(selector) => selector,
    };
    let presets = bundled_template_presets().map_err(|err| err.to_string())?;
    let ids = select_ids(&selector, &presets)?;
    let executable = std::env::current_exe().map_err(|err| err.to_string())?;
    let mut failures = Vec::new();

    for id in &ids {
        match inspect_sample(
            &executable,
            id,
            software_adapter_policy,
            import_fixture_worker,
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

fn parse_inspect_request(args: &[String]) -> Result<InspectRequest, String> {
    match args {
        [] => Ok(InspectRequest::Run("all".to_string())),
        [help] if matches!(help.as_str(), "-h" | "--help") => Ok(InspectRequest::Help),
        [selector] => Ok(InspectRequest::Run(selector.clone())),
        _ => Err(format!("usage: {INSPECT_USAGE}")),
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
    software_adapter_policy: GraphicsSoftwareAdapterPolicy,
    import_fixture_worker: Option<&Path>,
) -> Result<(), String> {
    let (_staging, project) = stage_inspection_project(id, software_adapter_policy)?;
    inspect_child(executable, id, &project, import_fixture_worker)
}

pub(super) fn inspect_one(args: Vec<String>) -> Result<(), String> {
    let [project] = args.as_slice() else {
        return Err("internal inspect child requires one project path".to_string());
    };
    acacia_editor_cli::cmd_editor(
        Some(Path::new(project)),
        acacia_editor_cli::EditorAction::Inspect,
    )
    .map_err(|err| err.to_string())
}

fn select_ids(selector: &str, presets: &[TemplatePreset]) -> Result<Vec<String>, String> {
    if selector == "all" {
        return Ok(presets.iter().map(|preset| preset.id.clone()).collect());
    }
    if presets.iter().any(|preset| preset.id == selector) {
        Ok(vec![selector.to_string()])
    } else {
        Err(format!(
            "unknown sample '{selector}'; expected all, core, 2d-minimal, 3d-minimal, rust-minimal, or nostd-minimal"
        ))
    }
}

fn inspect_child(
    executable: &Path,
    id: &str,
    project: &Path,
    import_fixture_worker: Option<&Path>,
) -> Result<(), String> {
    let signals = InspectionSignalScope::install()?;
    let mut command = Command::new(executable);
    command
        .arg("_inspect-one")
        .arg(project)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(worker) = import_fixture_worker {
        command.env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", worker);
    }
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
            let parent_pid = unsafe { libc::getpid() };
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
            let process_group = i32::try_from(process_id)
                .map_err(|_| format!("inspector process id {process_id} exceeds pid_t"))?;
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
                unsafe {
                    libc::sigaction(*signal, previous, std::ptr::null_mut());
                }
            }
        }
    }
}

#[cfg(unix)]
fn install_inspection_signal_handler(signal: libc::c_int) -> Result<libc::sigaction, String> {
    let mut action = unsafe { std::mem::zeroed::<libc::sigaction>() };
    action.sa_sigaction = inspection_signal_handler as *const () as usize;
    action.sa_flags = 0;
    let mut previous = unsafe { std::mem::zeroed::<libc::sigaction>() };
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
