use super::*;
use std::time::Instant;

const DEADLINE: Duration = Duration::from_secs(30);

fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + DEADLINE;
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_project_is_its_manifest_and_the_trees_it_has() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    assert_eq!(
        project_inputs(project.path()),
        [
            Input::ManifestDir(project.path().to_path_buf()),
            Input::File(project.path().join(".acaciaignore")),
            Input::Tree(project.path().join("assets")),
        ]
    );
}

#[test]
fn output_tools_leave_beside_the_sources_is_not_a_change() {
    // Hidden directories above the tree do not count, only those inside it.
    let tree = Input::Tree(PathBuf::from("/home/.cache/game/assets"));
    for source in [
        "a.acacia",
        ".acaciaignore",
        "scripts/csharp/Actor.cs",
        "scripts/rust/src/lib.rs",
    ] {
        assert!(tree.covers(&Path::new("/home/.cache/game/assets").join(source)));
    }
    for generated in [
        ".a.acacia.swp",
        "scripts/csharp/obj/project.assets.json",
        "scripts/csharp/bin/Debug/Actor.dll",
        "scripts/rust/target/debug/libgame.so",
        "caches/imports/generation",
    ] {
        assert!(!tree.covers(&Path::new("/home/.cache/game/assets").join(generated)));
    }
    assert!(!tree.covers(Path::new("/home/.cache/game/build/player")));
    let manifest_dir = Input::ManifestDir(PathBuf::from("/game"));
    assert!(manifest_dir.covers(Path::new("/game/my-game.acaprj")));
    assert!(!manifest_dir.covers(Path::new("/game/.hidden.acaprj")));
    assert!(!manifest_dir.covers(Path::new("/game/sub/my-game.acaprj")));
    assert!(!manifest_dir.covers(Path::new("/game/other.toml")));
}

/// Ends the watch also when a test fails.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Watch a folder while running `script`, in a shell that finds the log it is to
/// write at `$LOG`, and hand `body` that folder and the lines logged so far.
fn watching(script: &'static str, grace: Duration, body: impl FnOnce(&Path, &dyn Fn() -> Vec<String>)) -> Vec<String> {
    let directory = tempfile::tempdir().unwrap();
    let assets = directory.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let log = directory.path().join("log");
    let logged = || -> Vec<String> {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    };
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let inputs = [Input::Tree(assets.clone())];
        let (log, stop) = (&log, &stop);
        let watching = scope.spawn(move || {
            let command = || {
                let mut command = Command::new("sh");
                command.arg("-c").arg(script).env("LOG", log);
                command
            };
            run_until_stopped(command, &inputs, stop, grace)
        });
        let watched = StopOnDrop(stop);
        body(&assets, &logged);
        drop(watched);
        watching.join().unwrap().unwrap();
    });
    logged()
}

#[test]
fn a_running_command_is_stopped_and_started_again_when_an_input_changes() {
    let script = "echo started >> \"$LOG\"; exec sleep 60";
    watching(script, Duration::from_millis(100), |assets, logged| {
        eventually("the command never started", || logged().len() == 1);
        std::fs::write(assets.join("generated.txt"), "x").unwrap();
        eventually("a change did not run the command again", || logged().len() == 2);
        std::fs::create_dir(assets.join("obj")).unwrap();
        std::thread::sleep(QUIET * 3);
        assert_eq!(logged().len(), 2, "the command's own output ran it again");
    });
}

#[test]
fn a_command_that_heeds_the_end_of_its_input_ends_by_itself() {
    let script = "echo started >> \"$LOG\"; cat; echo cancelled >> \"$LOG\"";
    let log = watching(script, DEADLINE, |assets, logged| {
        eventually("the command never started", || logged().len() == 1);
        std::fs::write(assets.join("generated.txt"), "x").unwrap();
        eventually("a change did not run the command again", || logged().len() == 3);
    });
    assert_eq!(log, ["started", "cancelled", "started", "cancelled"]);
}

#[test]
fn acaciaignore_skips_ignored_changes_and_reloads_when_edited() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::write(project.path().join("watch.acaprj"), "[engine.packages]\nenabled = []\n").unwrap();
    std::fs::write(project.path().join(".acaciaignore"), "ignored.txt\n").unwrap();
    let log = project.path().join("log");
    let logged = || -> Vec<String> {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    let stop = AtomicBool::new(false);
    let inputs = project_inputs(project.path());
    std::thread::scope(|scope| {
        let (log, stop, inputs) = (&log, &stop, &inputs);
        let watching = scope.spawn(move || {
            let command = || {
                let mut command = Command::new("sh");
                command
                    .arg("-c")
                    .arg("echo started >> \"$LOG\"; exec sleep 60")
                    .env("LOG", log);
                command
            };
            run_until_stopped(command, inputs, stop, Duration::from_millis(100))
        });
        let watched = StopOnDrop(stop);
        eventually("the command never started", || logged().len() == 1);
        std::fs::write(assets.join("ignored.txt"), "one").unwrap();
        std::thread::sleep(QUIET * 3);
        assert_eq!(logged().len(), 1, "ignored file must not re-trigger watch");

        std::fs::write(project.path().join(".acaciaignore"), "").unwrap();
        eventually("editing .acaciaignore must re-trigger watch", || logged().len() == 2);

        std::fs::write(assets.join("ignored.txt"), "two").unwrap();
        eventually("newly allowed file must trigger watch", || logged().len() == 3);
        drop(watched);
        watching.join().unwrap().unwrap();
    });
}
