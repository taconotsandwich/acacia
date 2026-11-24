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
            Input::File(project.path().join("acacia.toml")),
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
    let file = Input::File(PathBuf::from("/game/acacia.toml"));
    assert!(file.covers(Path::new("/game/acacia.toml")));
    assert!(!file.covers(Path::new("/game/other.toml")));
}

#[test]
fn a_running_command_is_stopped_and_started_again_when_an_input_changes() {
    let directory = tempfile::tempdir().unwrap();
    let assets = directory.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let log = directory.path().join("log");
    let starts = {
        let log = log.clone();
        move || {
            std::fs::read_to_string(&log)
                .map(|text| text.lines().count())
                .unwrap_or(0)
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let watching = {
        let stop = stop.clone();
        let inputs = vec![Input::Tree(assets.clone())];
        let log = log.clone();
        std::thread::spawn(move || {
            run_until_stopped(
                || {
                    let mut command = Command::new("sh");
                    command.arg("-c").arg(format!(
                        "echo started >> '{}'; exec sleep 60",
                        log.display()
                    ));
                    command
                },
                &inputs,
                &stop,
            )
        })
    };
    eventually("the command never started", || starts() == 1);
    std::fs::write(assets.join("generated.txt"), "x").unwrap();
    eventually("a change did not run the command again", || starts() == 2);
    std::fs::create_dir(assets.join("obj")).unwrap();
    std::thread::sleep(QUIET * 3);
    assert_eq!(starts(), 2, "the command's own output ran it again");
    stop.store(true, Ordering::SeqCst);
    watching.join().unwrap().unwrap();
}
