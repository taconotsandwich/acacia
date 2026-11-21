//! What a second project's cold Play build compiles after a first project has
//! filled the shared engine build directory. `just verify
//! editor-play-image-reuse` runs it.

use super::*;
use crate::native_plugins::EngineSource;
use crate::native_plugins::play_image::benchmarks::{assert_reuse, build, isolate, project};

/// The isolated home the checking process runs in; set only for it.
const HOME: &str = "ACACIA_PLAY_IMAGE_REUSE_HOME";
/// Two prepared project directories, separated like `PATH`, checked in place
/// of the generated ones.
const PROJECTS: &str = "ACACIA_PLAY_IMAGE_REUSE_PROJECTS";

#[test]
#[ignore = "builds two project Play images from a cold engine build directory"]
fn a_second_project_compiles_no_engine_units() {
    let Some(home) = std::env::var_os(HOME) else {
        return check_in_isolated_home();
    };
    let home = PathBuf::from(home);
    let cache = acacia_paths::AcaciaPaths::discover()
        .unwrap()
        .native_build_cache_dir();
    assert!(
        cache.starts_with(&home),
        "the check must not use the real user cache"
    );
    let projects = match std::env::var_os(PROJECTS) {
        Some(list) => std::env::split_paths(&list).collect::<Vec<_>>(),
        None => vec![project(&home, "first", 1), project(&home, "second", 2)],
    };
    assert_eq!(projects.len(), 2, "{PROJECTS} names two projects");
    let first = build(&projects[0], false);
    println!("play-image-reuse first {first:?}");
    let second = build(&projects[1], false);
    println!("play-image-reuse second {second:?}");
    assert_reuse(&first, &second);
    std::fs::write(home.join("checked"), "").unwrap();
}

/// Rerun this test with a fresh home, so the shared directory starts cold and
/// nothing reaches the user's cache. Cargo and rustup keep their own homes.
fn check_in_isolated_home() {
    let root = EngineSource::editor_root()
        .unwrap()
        .join("target/acacia-dev/play-image-reuse");
    std::fs::create_dir_all(&root).unwrap();
    let home = tempfile::tempdir_in(&root).unwrap();
    let thread = std::thread::current();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            thread.name().unwrap(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOME, home.path());
    isolate(&mut command, home.path());
    assert!(command.status().unwrap().success());
    assert!(
        home.path().join("checked").is_file(),
        "the isolated check must have run"
    );
}
