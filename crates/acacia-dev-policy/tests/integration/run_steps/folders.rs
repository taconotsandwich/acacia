//! Build folders: a check removes a folder once its last step ends, unless
//! a process holds its lock, and holds the lock itself until then.

use std::process::Child;

use super::*;

/// A folder `made` fills, `use` reads and `hang` holds on to in tier `slow`:
/// the steps of one folder group.
fn held_folder_catalog() -> (Catalog, PathBuf) {
    let catalog = Catalog::new();
    let folder = catalog.root().join("state/target/held");
    let source = r#"
[metadata("groups=held")]
held:
    @echo '{"id":"made","folders":["__FOLDER__"]}'
    @echo '{"id":"use","folders":["__FOLDER__"]}'
    @echo '{"id":"hang","folders":["__FOLDER__"]}'

[group("any")]
[metadata("id=made", "timeout=30", "host=any")]
made:
    @mkdir -p "$RUN_STEPS_STATE/target/held"
    @touch "$RUN_STEPS_STATE/target/held/fixture"

[group("any")]
[metadata("id=use", "timeout=30", "host=any")]
use: made
    @test -f "$RUN_STEPS_STATE/target/held/fixture"
    @test -z "${RUN_STEPS_FAIL-}"
    @if [ -n "${RUN_STEPS_DAEMON-}" ]; then sh daemon.sh; fi

[group("slow")]
[metadata("id=hang", "timeout=60", "host=any")]
hang: use
    @echo $$ >"$RUN_STEPS_STATE/hang.pid"
    @sleep 30
"#;
    fs::write(
        catalog.root().join("daemon.sh"),
        concat!(
            "setsid sh -c 'echo $$ >\"$RUN_STEPS_STATE/daemon.tmp\" && ",
            "mv \"$RUN_STEPS_STATE/daemon.tmp\" \"$RUN_STEPS_STATE/daemon.pid\" && exec sleep 30' ",
            "</dev/null >/dev/null 2>&1 &\n",
            "until [ -e \"$RUN_STEPS_STATE/daemon.pid\" ]; do sleep 0.05; done\n"
        ),
    )
    .unwrap();
    fs::write(
        catalog.root().join("justfile"),
        source.replace("__FOLDER__", folder.to_str().unwrap()),
    )
    .unwrap();
    (catalog, folder)
}

#[test]
fn an_interrupted_check_frees_the_folders_of_its_groups() {
    let (catalog, folder) = held_folder_catalog();
    let child = catalog.command(&["check", "any", "slow"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("hang.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(folder.exists(), "the folder went while its last step ran");
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    assert!(
        !folder.exists(),
        "the folder outlived the interrupted run:\n{}",
        stdout(&output)
    );
}

fn the_lock_of(folder: &Path) -> PathBuf {
    let mut lock = folder.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

fn is_gone(folder: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(30);
    while folder.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    !folder.exists()
}

const HELD: &str = "is held, and is freed when its holder lets go";

#[test]
fn a_folder_no_process_holds_is_freed_by_the_check() {
    let (catalog, folder) = held_folder_catalog();
    let output = catalog.run(&["check", "any", "--step", "use"]);
    assert_exit(&output, 0);
    let text = stdout(&output);
    assert!(
        text.contains(&format!("run-steps: freed build folder {},", folder.display())),
        "{text}"
    );
    assert!(!text.contains(HELD), "{text}");
    assert!(!folder.exists(), "the folder is left");
}

/// The lock file stays where holders find it.
#[cfg(target_os = "linux")]
#[test]
fn the_lock_file_outlives_the_folder_it_guards() {
    let (catalog, folder) = held_folder_catalog();
    assert_exit(&catalog.run(&["check", "any", "--step", "use"]), 0);
    assert!(!folder.exists());
    assert!(the_lock_of(&folder).is_file(), "the lock went with the folder");
}

#[cfg(target_os = "linux")]
mod holder {
    use super::*;

    /// A process of its own that holds a shared lock on the folder's lock
    /// file until it is killed or dropped: it is the one process that has the
    /// file open.
    pub struct Holder(Child);

    impl Holder {
        pub fn take(folder: &Path) -> Self {
            let lock = the_lock_of(folder);
            fs::create_dir_all(lock.parent().unwrap()).unwrap();
            let holder = Self(
                Command::new("sh")
                    .args(["-c", "exec 8>>\"$1\" && flock --shared 8 && exec sleep 60", "sh"])
                    .arg(&lock)
                    .spawn()
                    .unwrap(),
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            while Instant::now() < deadline {
                let free = Command::new("flock")
                    .args(["--nonblock", "--exclusive"])
                    .arg(&lock)
                    .arg("true")
                    .status()
                    .unwrap()
                    .success();
                if !free {
                    return holder;
                }
                thread::sleep(Duration::from_millis(50));
            }
            panic!("the holder never took the lock");
        }

        pub fn release(self) {}
    }

    impl Drop for Holder {
        fn drop(&mut self) {
            self.0.kill().unwrap();
            self.0.wait().unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_held_folder_outlives_the_check_and_is_freed_when_its_holder_lets_go() {
    let (catalog, folder) = held_folder_catalog();
    let held = holder::Holder::take(&folder);
    let output = catalog.run(&["check", "any", "--step", "use"]);
    assert_exit(&output, 0);
    let text = stdout(&output);
    assert!(
        text.contains(&format!("run-steps: build folder {} {HELD}", folder.display())),
        "{text}"
    );
    assert!(!text.contains("freed build folder"), "{text}");
    thread::sleep(Duration::from_millis(500));
    assert!(folder.join("fixture").exists(), "the folder went under its holder");
    held.release();
    assert!(is_gone(&folder), "the folder outlived its holder");
}

#[cfg(target_os = "linux")]
#[test]
fn a_folder_whose_holder_is_killed_is_freed() {
    let (catalog, folder) = held_folder_catalog();
    let holder = holder::Holder::take(&folder);
    let output = catalog.run(&["check", "any", "--step", "use"]);
    assert_exit(&output, 0);
    assert!(stdout(&output).contains(HELD), "{}", stdout(&output));
    assert!(folder.exists(), "the folder went under its holder");
    holder.release();
    assert!(is_gone(&folder), "the folder outlived its killed holder");
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_check_leaves_a_held_folder_to_its_holder() {
    let (catalog, folder) = held_folder_catalog();
    let held = holder::Holder::take(&folder);
    let output = catalog
        .command(&["check", "any", "--step", "use"])
        .env("RUN_STEPS_FAIL", "1")
        .output()
        .unwrap();
    assert_exit(&output, 1);
    assert!(stdout(&output).contains(HELD), "{}", stdout(&output));
    assert!(folder.exists());
    held.release();
    assert!(is_gone(&folder));
}

#[test]
fn a_failed_check_frees_a_folder_no_process_holds() {
    let (catalog, folder) = held_folder_catalog();
    let output = catalog
        .command(&["check", "any", "--step", "use"])
        .env("RUN_STEPS_FAIL", "1")
        .output()
        .unwrap();
    assert_exit(&output, 1);
    assert!(stdout(&output).contains("freed build folder"), "{}", stdout(&output));
    assert!(!folder.exists(), "the folder is left");
}

#[cfg(target_os = "linux")]
#[test]
fn an_interrupted_check_leaves_a_held_folder_to_its_holder() {
    let (catalog, folder) = held_folder_catalog();
    let held = holder::Holder::take(&folder);
    let child = catalog.command(&["check", "any", "slow"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("hang.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    assert!(folder.exists(), "the folder went under its holder");
    held.release();
    assert!(is_gone(&folder), "the folder outlived its holder");
}

/// A catalog whose one step runs until stopped and whose group's list blocks,
/// as cargo does while another process holds its build directory.
fn blocked_list_catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("blocked.sh"),
        "echo $$ >\"$RUN_STEPS_STATE/list.pid\"\nexec sleep 60\n",
    )
    .unwrap();
    let source = r#"
[metadata("groups=blocked")]
blocked:
    @echo '{"id":"wait","group":"W","list":["sh","blocked.sh"]}'

[group("stuck")]
[metadata("id=wait", "timeout=0", "host=any")]
wait:
    @echo $$ >"$RUN_STEPS_STATE/step.pid"
    @sleep 60
"#;
    fs::write(catalog.root().join("justfile"), source).unwrap();
    catalog
}

/// Starts the check, interrupts it once its step runs and returns it with the
/// pid of the list that blocks, started by the worker that frees the group.
fn interrupted_with_a_blocked_list(catalog: &Catalog) -> (Child, String) {
    let child = catalog.command(&["check", "stuck"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("step.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    terminate(child.id());
    while catalog.state("list.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let list = catalog.state("list.pid").expect("the list never started");
    (child, list.trim().to_owned())
}

#[test]
fn a_second_signal_ends_a_check_whose_list_blocks_after_the_first() {
    let catalog = blocked_list_catalog();
    let (child, list) = interrupted_with_a_blocked_list(&catalog);
    assert!(alive(&list), "the list ended by itself");
    let signaled = Instant::now();
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    assert!(
        signaled.elapsed() < Duration::from_secs(8),
        "the second signal took {:?}",
        signaled.elapsed()
    );
    assert!(!alive(&list), "the list {list} outlived the runner");
}

#[test]
fn a_check_interrupted_once_does_not_wait_without_bound_for_a_blocked_list() {
    let catalog = blocked_list_catalog();
    let (child, list) = interrupted_with_a_blocked_list(&catalog);
    let signaled = Instant::now();
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 143);
    assert!(
        signaled.elapsed() < Duration::from_secs(30),
        "the check waited {:?} for the list",
        signaled.elapsed()
    );
    assert!(!alive(&list), "the list {list} outlived the runner");
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_removed_is_left_and_reported_not_as_held() {
    use std::os::unix::fs::PermissionsExt;

    let (catalog, folder) = held_folder_catalog();
    let parent = folder.parent().unwrap().to_owned();
    fs::create_dir_all(&folder).unwrap();
    fs::write(the_lock_of(&folder), "").unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
    let output = catalog.run(&["check", "any", "--step", "use"]);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert_exit(&output, 0);
    assert!(folder.exists(), "the folder is gone");
    let text = stdout(&output);
    assert!(!text.contains(HELD), "{text}");
    assert!(!text.contains("freed build folder"), "{text}");
    assert!(
        stderr(&output).contains(&format!("run-steps: cannot remove {}", folder.display())),
        "{}",
        stderr(&output)
    );
}

#[cfg(target_os = "linux")]
fn lock_is_free(folder: &Path) -> bool {
    Command::new("flock")
        .args(["--nonblock", "--exclusive"])
        .arg(the_lock_of(folder))
        .arg("true")
        .status()
        .unwrap()
        .success()
}

#[cfg(target_os = "linux")]
fn wait_for_state(catalog: &Catalog, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state(name).is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(catalog.state(name).is_some(), "the step never wrote {name}");
}

#[cfg(target_os = "linux")]
fn kill_recorded(catalog: &Catalog, name: &str) {
    if let Some(pid) = catalog.state(name) {
        let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_deferred_remover_leaves_a_folder_a_later_check_is_building_and_using() {
    let (catalog, folder) = held_folder_catalog();
    let held = holder::Holder::take(&folder);
    let first = catalog.run(&["check", "any", "--step", "use"]);
    assert_exit(&first, 0);
    assert!(stdout(&first).contains(HELD), "{}", stdout(&first));
    let second = catalog.command(&["check", "any", "slow"]).spawn().unwrap();
    wait_for_state(&catalog, "hang.pid");
    held.release();
    thread::sleep(Duration::from_secs(1));
    let survived = folder.join("fixture").exists();
    terminate(second.id());
    let output = second.wait_with_output().unwrap();
    kill_recorded(&catalog, "hang.pid");
    assert!(survived, "the old remover deleted the folder under the running check");
    assert_exit(&output, 143);
    assert!(is_gone(&folder), "the check left its folder:\n{}", stdout(&output));
}

#[cfg(target_os = "linux")]
#[test]
fn a_background_process_a_step_leaves_does_not_keep_the_folder_held() {
    let (catalog, folder) = held_folder_catalog();
    let output = catalog
        .command(&["check", "any", "--step", "use"])
        .env("RUN_STEPS_DAEMON", "1")
        .output()
        .unwrap();
    wait_for_state(&catalog, "daemon.pid");
    let free = lock_is_free(&folder);
    let alive_after = catalog.state("daemon.pid").is_some_and(|pid| alive(pid.trim()));
    kill_recorded(&catalog, "daemon.pid");
    assert_exit(&output, 0);
    assert!(alive_after, "the daemon ended with the check");
    assert!(free, "the daemon kept the lock");
    let text = stdout(&output);
    assert!(!text.contains(HELD), "{text}");
    assert!(!folder.exists(), "the folder is left");
}

#[cfg(target_os = "linux")]
#[test]
fn a_check_killed_with_sigkill_lets_go_of_its_locks() {
    let (catalog, folder) = held_folder_catalog();
    let mut child = catalog.command(&["check", "any", "slow"]).spawn().unwrap();
    wait_for_state(&catalog, "hang.pid");
    assert!(!lock_is_free(&folder), "the running check holds no lock");
    child.kill().unwrap();
    child.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !lock_is_free(&folder) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let free = lock_is_free(&folder);
    kill_recorded(&catalog, "hang.pid");
    assert!(free, "the killed check's lock outlived it");
}

/// A catalog whose two folder groups are one folder and one inside it.
#[cfg(target_os = "linux")]
fn nested_folder_catalog() -> (Catalog, PathBuf) {
    let catalog = Catalog::new();
    let outer = catalog.root().join("state/target/outer");
    let source = r#"
[metadata("groups=nested")]
nested:
    @echo '{"id":"outer","folders":["__OUTER__"]}'
    @echo '{"id":"inner","folders":["__OUTER__/inner"]}'

[group("nest")]
[metadata("id=outer", "timeout=30", "host=any")]
outer:
    @mkdir -p "$RUN_STEPS_STATE/target/outer"
    @touch "$RUN_STEPS_STATE/target/outer/fixture"

[group("nest")]
[metadata("id=inner", "timeout=30", "host=any")]
inner:
    @mkdir -p "$RUN_STEPS_STATE/target/outer/inner"
    @touch "$RUN_STEPS_STATE/target/outer/inner/fixture"
"#;
    fs::write(
        catalog.root().join("justfile"),
        source.replace("__OUTER__", outer.to_str().unwrap()),
    )
    .unwrap();
    (catalog, outer)
}

#[cfg(target_os = "linux")]
#[test]
fn removing_a_folder_waits_for_the_holder_of_a_folder_inside_it() {
    let (catalog, outer) = nested_folder_catalog();
    let held = holder::Holder::take(&outer.join("inner"));
    let output = catalog.run(&["check", "nest"]);
    assert_exit(&output, 0);
    thread::sleep(Duration::from_millis(500));
    assert!(
        outer.join("inner/fixture").exists(),
        "the outer folder's removal deleted a held folder:\n{}",
        stdout(&output)
    );
    held.release();
    assert!(is_gone(&outer), "the folders outlived their holder");
}
