//! Play against the CLI-built player of a whole project, frame for frame.
//!
//! The project is copied to `target/project-frames/<name>/project`, enables
//! this host's platform package and the adapter class the test's device
//! opened, and is built with the CLI that `ACACIA_PROJECT_FRAMES_CLI` names,
//! hosted beside the import worker `ACACIA_IMPORT_FIXTURE_WORKER_PATH` names.
//! Each frame is then captured twice, each time in a fresh process on a
//! controlled 1/60-second clock: once by the player booted from the built
//! data, and once by the Game View of an editor session whose Play is paused
//! at entry and stepped one frame at a time through the controlled play
//! child. Every pair must match byte for byte.
//!
//! `ACACIA_PROJECT_FRAMES_PROJECT` names the project, from the workspace
//! root when relative and the 2D sample by default, and
//! `ACACIA_PROJECT_FRAMES` the frames, `1 60 120` by default.
//! The captures stay beside the copy as `frames/<side>-<frame>.png`.
//!
//! ```text
//! ACACIA_PROJECT_FRAMES_PROJECT=~/game just verify gpu-project-frames
//! ```

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use acacia_gpu::{DeviceClass, GpuDevice};
use acacia_gpu_test_support::gpu_or_skip;

mod capture;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

const PROJECT_ENV: &str = "ACACIA_PROJECT_FRAMES_PROJECT";
const FRAMES_ENV: &str = "ACACIA_PROJECT_FRAMES";
const CLI_ENV: &str = "ACACIA_PROJECT_FRAMES_CLI";
const WORKER_ENV: &str = "ACACIA_IMPORT_FIXTURE_WORKER_PATH";
// What one capture process captures, set by the comparison that spawns it.
const ROOT_ENV: &str = "ACACIA_PROJECT_FRAMES_ROOT";
const SIDE_ENV: &str = "ACACIA_PROJECT_FRAMES_SIDE";
const FRAME_ENV: &str = "ACACIA_PROJECT_FRAMES_FRAME";
const ADAPTER_ENV: &str = acacia_gpu::adapter::GPU_TEST_ADAPTER_ENV;

#[test]
fn play_shows_the_frames_the_built_player_renders() {
    let Some(device) = gpu_or_skip(GpuDevice::new_with_config(&graphics())) else {
        return;
    };
    // Both sides open the adapter class this one did: the player through the
    // test's adapter selection, the play child through the project's policy.
    let software = device.adapter_info().device_class == DeviceClass::Software;
    drop(device);

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = workspace
        .join(std::env::var_os(PROJECT_ENV).unwrap_or_else(|| "samples/sample-2d-minimal".into()));
    let name = source.file_name().expect("the project has a folder name");
    let root = workspace.join("target/project-frames").join(name);
    let project = root.join("project");
    capture::stage(&source, &project, software);
    capture::build_player(
        &project,
        &root.join("tools"),
        Path::new(&required(CLI_ENV)),
        Path::new(&required(WORKER_ENV)),
    );
    capture::build_scripts(&project);
    let frames_dir = root.join("frames");
    std::fs::create_dir_all(&frames_dir).expect("create the captures folder");

    let mut differing = Vec::new();
    for frame in frames() {
        for side in ["player", "play"] {
            spawn_capture(&root, side, frame, software);
        }
        let open = |side: &str| {
            image::open(frames_dir.join(format!("{side}-{frame:04}.png")))
                .unwrap_or_else(|error| panic!("open the {side} capture of frame {frame}: {error}"))
                .to_rgba8()
        };
        let (player, play) = (open("player"), open("play"));
        assert_eq!(player.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(play.dimensions(), player.dimensions());
        let count = player
            .pixels()
            .zip(play.pixels())
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("frame {frame}: {count} of {} pixels differ", WIDTH * HEIGHT);
        if count != 0 {
            differing.push((frame, count));
        }
    }
    assert!(
        differing.is_empty(),
        "Play differs from the built player at (frame, pixels) {differing:?}; \
         the captures are in {}",
        frames_dir.display()
    );
}

/// One side of one frame, in this process: what the comparison spawns.
#[test]
#[ignore = "one capture, run in its own process by play_shows_the_frames_the_built_player_renders"]
fn capture() {
    let root = PathBuf::from(required(ROOT_ENV));
    let frame = required(FRAME_ENV).parse().expect("the frame is a number");
    let side = required(SIDE_ENV);
    let project = root.join("project");
    let pixels = match side.as_str() {
        "player" => capture::player(&project, frame),
        "play" => capture::play(&project, frame),
        side => panic!("{SIDE_ENV} names player or play, not {side}"),
    };
    image::save_buffer(
        root.join("frames").join(format!("{side}-{frame:04}.png")),
        &pixels,
        WIDTH,
        HEIGHT,
        image::ExtendedColorType::Rgba8,
    )
    .expect("save the capture");
}

fn spawn_capture(root: &Path, side: &str, frame: u32, software: bool) {
    let status = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "--exact",
            "project_frames::capture",
            "--ignored",
            "--nocapture",
        ])
        .env(ROOT_ENV, root)
        .env(SIDE_ENV, side)
        .env(FRAME_ENV, frame.to_string())
        .env(ADAPTER_ENV, if software { "software" } else { "hardware" })
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .expect("spawn the capture");
    assert!(
        status.success(),
        "the {side} capture of frame {frame} failed: {status}"
    );
}

fn frames() -> Vec<u32> {
    let frames = std::env::var(FRAMES_ENV).unwrap_or_else(|_| "1 60 120".to_owned());
    let frames: Vec<u32> = frames
        .split_whitespace()
        .map(|frame| {
            frame
                .parse()
                .unwrap_or_else(|_| panic!("{FRAMES_ENV} lists frame numbers, not {frame:?}"))
        })
        .collect();
    assert!(frames.iter().all(|&frame| frame > 0), "frames count from 1");
    frames
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn graphics() -> acacia_gpu::GraphicsConfig {
    let mut config = acacia_gpu::test_helpers::gpu_test_graphics_config();
    if let Some(backend) =
        acacia_runtime::graphics_backend_override().expect("the launch backend is valid")
    {
        config.backend = backend;
    }
    config
}
