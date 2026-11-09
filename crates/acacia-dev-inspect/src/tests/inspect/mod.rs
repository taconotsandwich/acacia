use super::*;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{
    process::{Child, Stdio},
    thread,
    time::Instant,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
const SIGNAL_PARENT_ENV: &str = "ACACIA_INSPECT_TEST_SIGNAL_PARENT";
#[cfg(any(target_os = "linux", target_os = "macos"))]
const PROCESS_GROUP_ENV: &str = "ACACIA_INSPECT_TEST_PROCESS_GROUP";
#[cfg(any(target_os = "linux", target_os = "macos"))]
const SLEEP_ENV: &str = "ACACIA_INSPECT_TEST_SLEEP";

fn presets() -> Vec<TemplatePreset> {
    [
        "sample-3d-minimal",
        "sample-2d-minimal",
        "sample-core",
        "sample-rust-minimal",
        "sample-nostd-minimal",
    ]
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
        [
            "sample-3d-minimal",
            "sample-2d-minimal",
            "sample-core",
            "sample-rust-minimal",
            "sample-nostd-minimal"
        ]
    );
}

#[test]
fn help_flags_do_not_start_inspection() {
    for flag in ["-h", "--help"] {
        let options =
            acacia_dev_support::SelectionOptions::parse("inspect", &[flag.into()]).unwrap();
        assert!(options.help);
        assert_eq!(options.selection, "all");
        let options = acacia_dev_support::SelectionOptions::parse(
            "inspect",
            &["sample-core".into(), flag.into()],
        )
        .unwrap();
        assert!(options.help);
        assert_eq!(options.selection, "sample-core");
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
    let source = acacia_project::scaffold::sample_project_path("sample-core").unwrap();
    let source_store = acacia_asset::ProjectImportStore::open(&source).unwrap();
    let source_generation = source_store.generation_sha256().unwrap().to_owned();
    let source_registry = source_store.registry().to_toml().unwrap();
    let (_staging, project) =
        stage_inspection_project("sample-core", GraphicsSoftwareAdapterPolicy::Forbid).unwrap();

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

#[cfg(any(target_os = "linux", target_os = "macos"))]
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

    // SAFETY: `kill` takes integers only; `processes.parent` is the inspector child spawned above
    // and not yet waited on, so its PID still names that process when `SIGINT` is sent.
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn inspection_sleep_helper() {
    if std::env::var_os(SLEEP_ENV).is_some() {
        thread::sleep(Duration::from_secs(30));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct InspectionTestProcesses {
    parent: Child,
    process_group: Option<i32>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl InspectionTestProcesses {
    fn new(parent: Child) -> Self {
        Self {
            parent,
            process_group: None,
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for InspectionTestProcesses {
    fn drop(&mut self) {
        if self.parent.try_wait().ok().flatten().is_none() {
            // SAFETY: `try_wait` just returned `None`, so `self.parent` is still running and
            // unreaped and its PID cannot have been recycled; `kill` passes no memory.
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
            // SAFETY: `process_group` is the leader PID the inspected child reported from
            // `std::process::id()` (always positive) after `isolate_process_group` made it a group
            // leader, so `-process_group` targets that one group, never the `-1` broadcast; no
            // memory is passed.
            unsafe {
                libc::kill(-process_group, libc::SIGKILL);
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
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
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{process}/stat")) else {
        return true;
    };
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.chars().next())
        .is_some_and(|state| matches!(state, 'X' | 'Z'))
}

#[cfg(target_os = "macos")]
fn process_has_exited(process: i32) -> bool {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: `info` is a local `proc_bsdinfo` slot, so the pointer is aligned
    // and writable for exactly `size` bytes, the length passed.
    let written = unsafe {
        libc::proc_pidinfo(
            process,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    // SAFETY: the `||` reads the slot only when proc_pidinfo wrote all `size`
    // bytes of it, so every field of the `proc_bsdinfo` is initialized.
    written != size || unsafe { info.assume_init() }.pbi_status == libc::SZOMB
}
