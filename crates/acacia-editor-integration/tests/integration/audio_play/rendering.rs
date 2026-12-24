//! A Play session that presents into the Game View drives the audio output
//! too.

use std::path::Path;
use std::sync::Arc;

use acacia_editor_play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_play::{FrameDescriptor, PlayModeBackend, PresentTarget};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_gpu::test_helpers::{GpuRequirement, gpu_requirement, gpu_test_adapter_policy};
use acacia_paths::AcaciaPaths;

use super::{enter, output_turn, write_manifest};

/// A project with `packages` whose authored adapter policy is the one the
/// test run asks for, so the session draws on the adapter under test.
fn presenting_project(root: &Path, packages: &[&str]) -> std::path::PathBuf {
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let software_adapter = match gpu_test_adapter_policy() {
        acacia_core::SoftwareAdapterPolicy::Forbid => "forbid",
        acacia_core::SoftwareAdapterPolicy::Require => "require",
        // No authored allow exists; a test build replaces forbid with the env policy.
        acacia_core::SoftwareAdapterPolicy::Allow => "forbid",
    };
    write_manifest(
        &project,
        packages,
        &format!("[graphics]\nsoftware_adapter = \"{software_adapter}\"\n"),
    );
    project
}

/// A ring the Game View would show, and the target that names it.
fn present_target(root: &Path, width: u32, height: u32) -> (FrameRing, PresentTarget) {
    let ring_path = root.join("game-1.ring");
    let ring = FrameRing::create(
        &ring_path,
        FrameDescriptor::new(1, width, height).unwrap(),
        FrameStorage::Memory,
    )
    .unwrap();
    let target = PresentTarget {
        ring_path,
        descriptor: ring.descriptor(),
        scale: 1.0,
    };
    (ring, target)
}

#[test]
fn presenting_play_advances_dsp_time_across_frames() {
    crate::initialize_editor_registry();
    let _turn = output_turn();
    let temp = tempfile::tempdir().unwrap();
    let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-audio"]);
    let (ring, present) = present_target(temp.path(), 32, 24);
    let mut backend =
        RuntimePlayBackend::new(&["acacia-audio"]).with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
    backend.set_present(present).unwrap();
    match enter(&mut backend, &project) {
        Ok(()) => {}
        Err(error) if error.to_string().contains("no GPU adapter") && gpu_requirement() == GpuRequirement::Optional => {
            eprintln!("skip: {error}");
            return;
        }
        Err(error) => panic!("enter play: {error}"),
    }
    let clock = Arc::clone(
        &backend
            .session_world()
            .unwrap()
            .resource::<acacia_audio::AudioClock>()
            .0,
    );
    let started = clock.current_samples();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while clock.current_samples() == started && std::time::Instant::now() < deadline {
        backend.step(1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let advanced = clock.current_samples();
    while ring.newest_sequence() == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let presented = ring.newest_sequence();
    backend.exit().unwrap();
    assert!(presented > 0, "the session must present the frames it ticks");
    assert!(
        advanced > started,
        "a presenting Play must drive the project's audio output: DSP time stayed at {started} samples"
    );
}
