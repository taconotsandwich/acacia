#[cfg(unix)]
use std::sync::{
    atomic::{AtomicI32, Ordering},
    Mutex, MutexGuard,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use acacia_project::scaffold::{
    bundled_template_presets, create_project, ScaffoldOptions, TemplatePreset,
};
use wait_timeout::ChildExt;

const INSPECT_TIMEOUT: Duration = Duration::from_secs(15);
const INSPECT_USAGE: &str = "just inspect [all|core|2d-minimal|3d-minimal|rust-minimal]";

#[derive(Debug, Eq, PartialEq)]
enum InspectRequest {
    Help,
    Run(String),
}

pub(super) fn inspect(args: Vec<String>) -> Result<(), String> {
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
        match inspect_sample(&executable, id) {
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

fn inspect_sample(executable: &Path, id: &str) -> Result<(), String> {
    let (_staging, project) = stage_inspection_project(id)?;
    inspect_child(executable, id, &project)
}

fn stage_inspection_project(id: &str) -> Result<(tempfile::TempDir, PathBuf), String> {
    let staging = tempfile::tempdir()
        .map_err(|err| format!("create isolated inspector project for {id}: {err}"))?;
    let project = staging.path().join(id);
    create_project(
        &project,
        id,
        ScaffoldOptions {
            force: false,
            template_id: id.to_string(),
            skip_git_init: true,
            engine_paths: None,
        },
    )
    .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    build_staged_native_plugins(id, &project)?;
    Ok((staging, project))
}

/// Compile whatever native plugin crates the staged sample declares.
///
/// A sample whose gameplay lives in a Rust plugin cannot be inspected until its
/// dylib exists - the editor refuses to enter play without it - and the staging
/// directory is a fresh temporary copy every run, so there is never a prebuilt
/// artifact to inherit. This runs in the parent process on purpose: it is a cold
/// cargo build, far longer than the child inspector's timeout, and charging it to
/// the child would turn a slow compile into a spurious inspection failure.
/// Samples that declare no plugins do not pay for this.
fn build_staged_native_plugins(id: &str, project: &Path) -> Result<(), String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project)
        .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    acacia_project::native_plugins::build_runtime_plugin_dylibs(project, &manifest, &|| false)
        .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    Ok(())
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
            "unknown sample '{selector}'; expected all, core, 2d-minimal, 3d-minimal, or rust-minimal"
        ))
    }
}

fn inspect_child(executable: &Path, id: &str, project: &Path) -> Result<(), String> {
    let signals = InspectionSignalScope::install()?;
    let mut command = Command::new(executable);
    command
        .arg("_inspect-one")
        .arg(project)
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
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::{
        process::{Child, Stdio},
        thread,
        time::Instant,
    };

    #[cfg(target_os = "linux")]
    const SIGNAL_PARENT_ENV: &str = "ACACIA_INSPECT_TEST_SIGNAL_PARENT";
    #[cfg(target_os = "linux")]
    const PROCESS_GROUP_ENV: &str = "ACACIA_INSPECT_TEST_PROCESS_GROUP";
    #[cfg(target_os = "linux")]
    const SLEEP_ENV: &str = "ACACIA_INSPECT_TEST_SLEEP";

    fn presets() -> Vec<TemplatePreset> {
        ["3d-minimal", "2d-minimal", "core", "rust-minimal"]
            .into_iter()
            .map(|id| TemplatePreset {
                id: id.to_string(),
                label: id.to_string(),
            })
            .collect()
    }

    #[test]
    fn all_selects_catalog_order() {
        assert_eq!(
            select_ids("all", &presets()).unwrap(),
            ["3d-minimal", "2d-minimal", "core", "rust-minimal"]
        );
    }

    #[test]
    fn help_flags_do_not_start_inspection() {
        for flag in ["-h", "--help"] {
            assert_eq!(
                parse_inspect_request(&[flag.to_string()]).unwrap(),
                InspectRequest::Help
            );
        }
    }

    #[test]
    fn old_sample_names_are_rejected() {
        for id in ["default", "2d", "3d", "scaffold-project"] {
            assert!(select_ids(id, &presets()).is_err());
        }
    }

    #[test]
    fn inspection_project_does_not_alias_canonical_sample() {
        let source = acacia_project::scaffold::sample_project_path("core").unwrap();
        let source_store = acacia_asset::ProjectImportStore::open(&source).unwrap();
        let source_generation = source_store.generation_sha256().unwrap().to_owned();
        let source_registry = source_store.registry().to_toml().unwrap();
        let (_staging, project) = stage_inspection_project("core").unwrap();

        assert_ne!(
            std::fs::canonicalize(&source).unwrap(),
            std::fs::canonicalize(&project).unwrap()
        );
        let mut write = acacia_asset::ProjectImportStore::begin_write(&project).unwrap();
        let asset_id = write.registry().all_entries().first().unwrap().id();
        write
            .registry_mut()
            .replace_labels(asset_id, vec!["staged".to_owned()])
            .unwrap();
        let staged_store = write.commit().unwrap();
        assert_eq!(
            staged_store.registry().lookup(asset_id).unwrap().labels(),
            ["staged"]
        );

        let source_store = acacia_asset::ProjectImportStore::open(&source).unwrap();
        assert_eq!(source_store.generation_sha256(), Some(&source_generation));
        assert_eq!(source_store.registry().to_toml().unwrap(), source_registry);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn interrupt_kills_the_inspection_process_group() {
        let staging = tempfile::tempdir().unwrap();
        let pid_path = staging.path().join("inspection-pids");
        let executable = std::env::current_exe().unwrap();
        let parent = Command::new(&executable)
            .args([
                "--exact",
                "inspect::tests::inspection_signal_parent_helper",
                "--nocapture",
            ])
            .env(SIGNAL_PARENT_ENV, &pid_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut processes = InspectionTestProcesses::new(parent);
        let (leader, sleeper) = wait_for_test_pids(&pid_path);
        processes.process_group = Some(leader);

        let signal_result = unsafe { libc::kill(processes.parent.id() as i32, libc::SIGINT) };
        assert_eq!(signal_result, 0);
        let status = processes
            .parent
            .wait_timeout(Duration::from_secs(5))
            .unwrap()
            .expect("inspection signal parent did not exit");
        assert!(!status.success());
        assert!(
            wait_for_processes_to_exit(&[leader, sleeper], Duration::from_secs(5)),
            "inspection process group survived its parent's interrupt"
        );
        processes.process_group = None;
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn inspection_signal_parent_helper() {
        let Some(pid_path) = std::env::var_os(SIGNAL_PARENT_ENV) else {
            return;
        };
        let executable = std::env::current_exe().unwrap();
        let signals = InspectionSignalScope::install().unwrap();
        let mut command = Command::new(executable);
        command
            .args([
                "--exact",
                "inspect::tests::inspection_process_group_helper",
                "--nocapture",
            ])
            .env(PROCESS_GROUP_ENV, pid_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        isolate_process_group(&mut command);
        let mut child = command.spawn().unwrap();
        signals.activate(child.id()).unwrap();
        let _ = child.wait();
        signals.clear();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn inspection_process_group_helper() {
        let Some(pid_path) = std::env::var_os(PROCESS_GROUP_ENV) else {
            return;
        };
        let executable = std::env::current_exe().unwrap();
        let mut sleeper = Command::new(executable)
            .args([
                "--exact",
                "inspect::tests::inspection_sleep_helper",
                "--nocapture",
            ])
            .env(SLEEP_ENV, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        if let Err(err) = std::fs::write(
            &pid_path,
            format!("{} {}", std::process::id(), sleeper.id()),
        ) {
            let _ = sleeper.kill();
            let _ = sleeper.wait();
            panic!("write inspection process ids: {err}");
        }
        let _ = sleeper.wait();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn inspection_sleep_helper() {
        if std::env::var_os(SLEEP_ENV).is_some() {
            thread::sleep(Duration::from_secs(30));
        }
    }

    #[cfg(target_os = "linux")]
    struct InspectionTestProcesses {
        parent: Child,
        process_group: Option<i32>,
    }

    #[cfg(target_os = "linux")]
    impl InspectionTestProcesses {
        fn new(parent: Child) -> Self {
            Self {
                parent,
                process_group: None,
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for InspectionTestProcesses {
        fn drop(&mut self) {
            if self.parent.try_wait().ok().flatten().is_none() {
                unsafe {
                    libc::kill(self.parent.id() as i32, libc::SIGINT);
                }
                if self
                    .parent
                    .wait_timeout(Duration::from_secs(1))
                    .ok()
                    .flatten()
                    .is_none()
                {
                    let _ = self.parent.kill();
                    let _ = self.parent.wait();
                }
            }
            if let Some(process_group) = self.process_group {
                unsafe {
                    libc::kill(-process_group, libc::SIGKILL);
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn wait_for_test_pids(path: &Path) -> (i32, i32) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(contents) = std::fs::read_to_string(path) {
                let pids = contents
                    .split_whitespace()
                    .map(str::parse::<i32>)
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap();
                if let [leader, sleeper] = pids.as_slice() {
                    return (*leader, *sleeper);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("inspection process group did not become ready");
    }

    #[cfg(target_os = "linux")]
    fn wait_for_processes_to_exit(processes: &[i32], timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if processes.iter().all(|process| process_has_exited(*process)) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        processes.iter().all(|process| process_has_exited(*process))
    }

    #[cfg(target_os = "linux")]
    fn process_has_exited(process: i32) -> bool {
        let path = PathBuf::from(format!("/proc/{process}/stat"));
        let Ok(stat) = std::fs::read_to_string(path) else {
            return true;
        };
        stat.rsplit_once(") ")
            .and_then(|(_, fields)| fields.chars().next())
            .is_some_and(|state| matches!(state, 'X' | 'Z'))
    }
}
