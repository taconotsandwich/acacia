use acacia_test::{TestHost, TestLanguage, TestPresentation};
use acacia_test_runner::{TestRunRequest, TestRuntime, TestTarget};

use crate::support::import_worker;
use crate::support::managed_project;
use crate::support::project as project_support;

#[test]
#[ignore = "publishes a browser-wasm managed project and executes it in a fresh headless browser"]
fn managed_cases_execute_in_the_browser_player_with_packed_assets() {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_WEB_TEST_PROJECT",
        "ManagedTestProject",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    let manifest_path = project.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    std::fs::write(
        &manifest_path,
        manifest.replace(
            "enabled = [\"acacia-script-cs\", \"acacia-input\"]",
            "enabled = [\"acacia-script-cs\", \"acacia-input\", \"acacia-window\", \"acacia-platform-web\"]",
        ),
    )
    .unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    eprintln!("Managed browser qualification: {}", project.display());
    let runner = project_support::runner();
    managed_project::discover(&runner, project);
    import_worker::stage_fresh_import_worker(project);
    managed_project::run_cases(
        &runner,
        project,
        TestHost::Player,
        TestRuntime::Default,
        TestTarget::Web,
    );
}

#[test]
#[ignore = "publishes a browser-wasm managed project and drains real scheme changes in a fresh headless browser"]
fn managed_scheme_changes_drain_in_the_browser_player() {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_WEB_TEST_PROJECT",
        "ManagedTestProject",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    let manifest_path = project.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    std::fs::write(
        &manifest_path,
        manifest.replace(
            "enabled = [\"acacia-script-cs\", \"acacia-input\"]",
            "enabled = [\"acacia-script-cs\", \"acacia-input\", \"acacia-window\", \"acacia-platform-web\"]",
        ),
    )
    .unwrap();
    for (relative, source) in [
        (
            "assets/scripts/csharp/Tests/ManagedCases.cs",
            include_str!("managed_web_project/ManagedSchemeCase.cs"),
        ),
        (
            "settings/project/input.acaciadata",
            include_str!("managed_web_project/input.acaciadata"),
        ),
    ] {
        let path = project.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    eprintln!(
        "Managed browser scheme qualification: {}",
        project.display()
    );
    let runner = project_support::runner();
    let cases = runner
        .discover(project, Default::default())
        .expect("discover the authored scheme case");
    assert_eq!(cases.len(), 1, "{cases:#?}");
    import_worker::stage_fresh_import_worker(project);

    let mut request = TestRunRequest::new(project);
    request.host = Some(TestHost::Player);
    request.target = TestTarget::Web;
    let report = runner
        .run(&request, |_| {})
        .expect("drain browser scheme changes");
    assert_eq!(report.results.len(), 1, "{report:#?}");
    let result = &report.results[0];
    assert!(result.passed(), "{result:#?}");
    assert!(
        result
            .observations
            .iter()
            .any(|entry| entry.name == "records_in_one_drain" && entry.value == 3),
        "{result:#?}"
    );
    assert!(
        result.logs.iter().any(|log| log.level == "error"
            && log
                .message
                .contains("managed scheme case reached the browser console")),
        "{result:#?}"
    );
}

#[test]
#[ignore = "publishes a rendering3d browser Player and verifies live GPU frame evidence"]
fn managed_camera_frames_are_captured_in_the_browser_player() {
    capture_camera_frames(false);
}

#[test]
#[ignore = "publishes a rendering2d browser Player and verifies live GPU frame evidence"]
fn managed_2d_camera_frames_are_captured_in_the_browser_player() {
    capture_camera_frames(true);
}

fn capture_camera_frames(two_dimensional: bool) {
    let temporary = project_support::QualificationDirectory::new(
        "ACACIA_MANAGED_WEB_TEST_PROJECT",
        "ManagedTestProject",
    );
    let project = &temporary.project;
    managed_project::create_project(project);
    let manifest_path = project.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    let rendering = if two_dimensional {
        "acacia-rendering2d"
    } else {
        "acacia-rendering3d"
    };
    std::fs::write(
        &manifest_path,
        manifest.replace(
            "enabled = [\"acacia-script-cs\", \"acacia-input\"]",
            &format!("enabled = [\"acacia-script-cs\", \"acacia-input\", \"{rendering}\", \"acacia-window\", \"acacia-platform-web\"]"),
        ),
    )
    .unwrap();
    // Replace shared inputs in place so another flavor can reset the same project.
    for (relative, source) in [
        (
            "assets/scripts/csharp/Tests/ManagedCases.cs",
            include_str!("managed_web_project/ManagedCaptureCase.cs"),
        ),
        (
            "assets/worlds/counter.acacia",
            include_str!("managed_web_project/camera.acacia"),
        ),
        (
            "settings/player/player.acaciadata",
            include_str!("managed_web_project/player.acaciadata"),
        ),
    ] {
        let path = project.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let source = if two_dimensional {
            source
                .replace("Cameras3D", "Cameras2D")
                .replace("Camera3D", "Camera2D")
                .replace("ClearColor", "Background")
                .replace("dimension = \"3d\"", "dimension = \"2d\"")
                .replace(
                    "[node.transform_3d]\nposition = [0.0, 0.0, -6.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]",
                    "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]",
                )
        } else {
            source.to_owned()
        };
        std::fs::write(path, source).unwrap();
    }
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    eprintln!("Managed browser GPU qualification: {}", project.display());
    let runner = project_support::runner();
    let cases = runner
        .discover(project, Default::default())
        .expect("discover the authored camera case");
    assert_eq!(cases.len(), 1, "{cases:#?}");
    let case = &cases[0];
    assert_eq!(case.name, "CapturesLiveCameraChanges");
    assert_eq!(case.language, TestLanguage::Csharp);
    assert_eq!(case.options.host, TestHost::Player);
    assert_eq!(case.options.presentation, TestPresentation::Offscreen);
    assert!(!project.join("fixture-ran.txt").exists());
    assert!(!project.join("gameplay-ran.txt").exists());
    import_worker::stage_fresh_import_worker(project);

    let mut request = TestRunRequest::new(project);
    request.ids.push(case.id.clone());
    request.host = Some(TestHost::Player);
    request.target = TestTarget::Web;
    let report = runner
        .run(&request, |_| {})
        .expect("capture browser frames");
    assert_eq!(report.results.len(), 1, "{report:#?}");
    let result = &report.results[0];
    assert!(result.passed(), "{result:#?}");
    let observed_frame = |name: &str| {
        result
            .observations
            .iter()
            .find(|entry| entry.name == name)
            .and_then(|entry| entry.value.as_u64())
            .unwrap_or_else(|| panic!("missing {name}: {result:#?}"))
    };
    assert!(observed_frame("red_frame") > 0);
    assert!(observed_frame("green_frame") > observed_frame("red_frame"));
    assert!(observed_frame("gameplay_updates") > 0);
    assert!(
        result
            .observations
            .iter()
            .any(|entry| { entry.name == "capture_teardown_completed" && entry.value == true })
    );

    let mut captures = Vec::new();
    for (name, channel) in [("red.actual.png", 0), ("green.actual.png", 1)] {
        let path = result
            .artifacts
            .iter()
            .find(|path| {
                std::path::Path::new(path)
                    .file_name()
                    .is_some_and(|file| file == name)
            })
            .unwrap_or_else(|| panic!("missing retained {name}: {result:#?}"));
        let bytes = std::fs::read(path).unwrap();
        let pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .expect("retained capture must be a real PNG")
            .into_rgba8();
        // The unaligned width also exercises the browser readback's padded rows.
        assert_eq!(pixels.dimensions(), (321, 241), "{name}");
        // The production HDR tonemapper determines exact display-space bytes.
        // Every pixel must still prove the authored opaque red or green clear.
        let mismatches = pixels
            .pixels()
            .filter(|pixel| {
                pixel[3] != 255
                    || pixel[channel] < 96
                    || (0..3).any(|other| {
                        other != channel && u16::from(pixel[channel]) < u16::from(pixel[other]) + 64
                    })
            })
            .count();
        assert_eq!(
            mismatches,
            0,
            "{name}: expected dominant channel {channel}; first pixel {:?}",
            pixels.get_pixel(0, 0)
        );
        captures.push(bytes);
    }
    assert_ne!(
        captures[0], captures[1],
        "camera mutation reused a stale capture"
    );
}
