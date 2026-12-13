use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use acacia_core::AssetId;

use super::{budget, forward_child_output, wait_for_budget, watchdog};
use crate::clip::VideoClip;
use crate::decode::budget::DecodeBudget;
use crate::stream::StreamState;

const DECODE_CHILD_FILTER: &str =
    "stream::tests::stress_soak::large_fixture::four_simultaneous_1080p_surfaces_decode_child";
const FIXTURE_PATH_ENVIRONMENT: &str = "ACACIA_VIDEO_LARGE_FIXTURE";
const FIXTURE_UNAVAILABLE_EXIT_CODE: i32 = 77;
// Bound the fixture encode on hosts sharing resources with other tests.
const FIXTURE_GENERATOR_TIMEOUT: Duration = Duration::from_secs(120);
// Four one-frame decodes normally finish in seconds; this bounds a stalled decoder in CI.
const DECODE_CHILD_TIMEOUT: Duration = Duration::from_secs(30);

struct GeneratedFixture {
    directory: PathBuf,
    path: PathBuf,
}

impl Drop for GeneratedFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn raw_stderr(message: &str) {
    writeln!(std::io::stderr().lock(), "{message}").expect("write test skip reason");
}

fn generate_large_fixture() -> Option<GeneratedFixture> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("video crate lives under workspace/crates");
    let output_dir = workspace.join("target").join(format!(
        "acacia-video-stress-large-{}-{}",
        std::process::id(),
        AssetId::new()
    ));
    std::fs::create_dir_all(&output_dir).expect("create large fixture target directory");
    let generated_fixture = GeneratedFixture {
        path: output_dir.join("full_hd.webm"),
        directory: output_dir,
    };
    // Cargo places this test in the profile's deps directory and the
    // generator built by the producer in the profile directory itself.
    let test_binary = std::env::current_exe().expect("locate the video test binary");
    let profile_dir = test_binary
        .parent()
        .and_then(Path::parent)
        .expect("Cargo profile directory above the test's deps directory");
    let generator = profile_dir.join(format!("acacia-video-fixtures{}", std::env::consts::EXE_SUFFIX));
    assert!(
        generator.is_file(),
        "missing fixture generator {}; run cargo build --locked -p acacia-video-fixtures in the test profile",
        generator.display()
    );
    let mut command = Command::new(generator);
    command.args(["--large", "--output"]).arg(&generated_fixture.directory);
    let output = watchdog::output(
        &mut command,
        "four simultaneous 1080p surfaces fixture generator",
        FIXTURE_GENERATOR_TIMEOUT,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    if output.status.code() == Some(FIXTURE_UNAVAILABLE_EXIT_CODE) {
        forward_child_output(&output);
        raw_stderr("SKIP four simultaneous 1080p surfaces: host cannot generate the fixture (exit 77)");
        return None;
    }
    assert!(
        output.status.success(),
        "four simultaneous 1080p surfaces: fixture generator exited {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        generated_fixture.path.is_file(),
        "four simultaneous 1080p surfaces: successful fixture generator produced no full_hd.webm\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Some(generated_fixture)
}

fn decode_four_surfaces(path: &Path) {
    let bytes = std::fs::read(path).expect("read generated full-HD fixture");
    let clip = Arc::new(VideoClip::from_bytes(&bytes).expect("load generated full-HD fixture"));
    assert_eq!((clip.width, clip.height), (1920, 1080));
    let decode_budget = budget();
    let mut streams: Vec<StreamState> = (0..4)
        .map(|_| {
            StreamState::for_clip(Arc::clone(&clip), &decode_budget).expect("four surfaces fit the decoder budget")
        })
        .collect();
    for stream in &mut streams {
        stream.poll_frame(0.0).expect("start full-HD decode");
    }
    for stream in &mut streams {
        stream
            .frame_at_blocking(0.0)
            .expect("decode full-HD frame")
            .expect("full-HD picture");
    }
    assert_eq!(decode_budget.live_decoders(), 4);
    let frame_bytes: usize = streams
        .iter()
        .map(|stream| {
            let planes = stream
                .current()
                .expect("full-HD frame")
                .to_yuv420_planes()
                .expect("frame planes");
            planes.y.len() + planes.u.len() + planes.v.len()
        })
        .sum();
    println!(
        "simultaneous_1080p surfaces=4 decoded_bytes={frame_bytes} decoder_cap={}",
        DecodeBudget::MAX_DECODERS
    );
    assert_eq!(frame_bytes, 4 * 1920 * 1080 * 3 / 2);
    drop(streams);
    wait_for_budget(&decode_budget);
}

#[test]
#[ignore = "bounded child selected exactly by its simultaneous-surface parent"]
fn four_simultaneous_1080p_surfaces_decode_child() {
    let path = std::env::var_os(FIXTURE_PATH_ENVIRONMENT)
        .map(PathBuf::from)
        .expect("generated large fixture path missing");
    decode_four_surfaces(&path);
}

#[test]
fn four_simultaneous_1080p_surfaces_decode_within_the_eight_surface_cap() {
    let Some(generated_fixture) = generate_large_fixture() else {
        return;
    };
    let mut command = Command::new(std::env::current_exe().expect("current video test executable"));
    command
        .args([
            "--exact",
            DECODE_CHILD_FILTER,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(FIXTURE_PATH_ENVIRONMENT, &generated_fixture.path);
    let output = watchdog::output(
        &mut command,
        "four simultaneous 1080p surfaces decode child",
        DECODE_CHILD_TIMEOUT,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    forward_child_output(&output);
    assert!(
        output.status.success(),
        "four simultaneous 1080p surfaces decode child failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
