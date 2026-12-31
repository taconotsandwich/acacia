//! The Player images of runs in one project folder. A builder stands in for
//! `project_image`, bundling a worker script where a Player build bundles its
//! image.

use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use acacia_asset::RuntimeRole;
use acacia_build::TargetPlatform;
use acacia_test::TestHost;

use super::{execution::recording_worker, *};
use crate::{TestImage, TestRunReport, TestRunner, runner::RunImages};

/// How long the first run waits for the second to bundle its image.
const OTHER_RUN: Duration = Duration::from_secs(60);

/// A project folder with a Player case, and the App image that discovers it.
fn player_project() -> (tempfile::TempDir, TestDescriptor, TestImage) {
    let directory = tempfile::tempdir().unwrap();
    let mut case = descriptor();
    case.options.host = TestHost::Player;
    let app = directory.path().join("app-worker");
    recording_worker(&app, std::slice::from_ref(&case), "app");
    (directory, case, TestImage::native(app))
}

/// Bundle a Player image whose `case` tells `marker` into the images of a run,
/// where a Player build for this host bundles it.
fn bundle_player(images: &RunImages, case: &TestDescriptor, marker: &str) -> Result<TestImage, TestFailure> {
    let bundle_dir = images
        .folder
        .bundle_dir(RuntimeRole::Client, TargetPlatform::detect_host())
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
    std::fs::create_dir_all(&bundle_dir).unwrap();
    let executable = bundle_dir.join("player");
    recording_worker(&executable, std::slice::from_ref(case), marker);
    Ok(TestImage::native(executable))
}

/// What the case of a run that passed saw of its Player image.
fn told(report: &TestRunReport) -> String {
    assert!(report.passed(), "{report:?}");
    report.results[0].observations[0].value.as_str().unwrap().to_owned()
}

/// The names in `folder`.
fn entries(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn two_player_runs_at_once_in_one_project_folder_each_keep_the_image_they_built() {
    let (project, case, app) = player_project();
    let (bundled, second_bundled) = mpsc::channel();
    let second_bundled = Mutex::new(second_bundled);
    let builds = Mutex::new(0);
    // The first run starts its image only once the second has bundled its own.
    let runner = TestRunner::with_run_builder(move |_, request, images, _| match request.host {
        TestHost::App => Ok(app.clone()),
        TestHost::Player => {
            let build = {
                let mut builds = builds.lock().unwrap();
                *builds += 1;
                *builds
            };
            let image = bundle_player(images, &case, &build.to_string())?;
            if build == 1 {
                second_bundled.lock().unwrap().recv_timeout(OTHER_RUN).unwrap();
            } else {
                bundled.send(()).unwrap();
            }
            Ok(image)
        }
        host => panic!("unexpected {host:?} build"),
    });
    let mut seen: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| runner.run(&TestRunRequest::new(project.path()), |_| {})))
            .collect();
        runs.into_iter()
            .map(|run| told(&run.join().unwrap().unwrap()))
            .collect()
    });
    seen.sort();
    assert_eq!(seen, ["1", "2"], "a run started the Player image of another");
    assert_eq!(entries(&project.path().join("builds/runs")), Vec::<String>::new());
}

#[test]
fn the_folder_of_a_player_run_goes_when_it_ends_and_with_it_that_of_a_killed_runner() {
    let (project, case, app) = player_project();
    let runs = project.path().join("builds/runs");
    let host = TargetPlatform::detect_host().package_token();
    // What a killed runner left: its folder with a Player image in it, and its
    // lock file, which nothing holds any more.
    std::fs::create_dir_all(runs.join("1-0").join(format!("client-{host}"))).unwrap();
    std::fs::write(runs.join("1-0.lock"), "").unwrap();
    let during = Arc::new(Mutex::new(Vec::new()));
    let runner = TestRunner::with_run_builder({
        let during = Arc::clone(&during);
        let runs = runs.clone();
        move |_, request, images, _| match request.host {
            TestHost::App => Ok(app.clone()),
            TestHost::Player => {
                let image = bundle_player(images, &case, "player")?;
                *during.lock().unwrap() = entries(&runs);
                Ok(image)
            }
            host => panic!("unexpected {host:?} build"),
        }
    });
    let report = runner.run(&TestRunRequest::new(project.path()), |_| {}).unwrap();
    assert_eq!(told(&report), "player");
    let during = during.lock().unwrap().clone();
    let [folder, lock_file] = during.as_slice() else {
        panic!("a run has its folder and its lock file alone: {during:?}");
    };
    assert_eq!(lock_file, &format!("{folder}.lock"));
    assert_ne!(folder, "1-0");
    assert_eq!(entries(&runs), Vec::<String>::new());
}
