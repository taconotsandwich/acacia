//! The editor-perf harness's own tests: every scenario runs and is
//! measured, and the shell really draws into the offscreen target. They
//! share the harness's modules with its binary, whose options and output
//! half is dead here.

mod measure;
#[allow(dead_code)]
mod report;
mod rig;
#[allow(dead_code)]
mod scenarios;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::collections::BTreeSet;

use acacia_gpu::TextureStore;
use acacia_render::FrameTarget;

use crate::report::Report;
use crate::rig::{Rig, HEIGHT, WIDTH};
use crate::scenarios::Scenario;

/// Enough frames for every scenario's script, few enough for a debug build.
const FRAMES: usize = 40;

#[test]
fn every_scenario_measures_frames_on_the_offscreen_target() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let report = Report::measure(&gpu, None, &Scenario::ALL, FRAMES);
    let names: Vec<&str> = report.scenarios.iter().map(|s| s.name.as_str()).collect();
    let all: Vec<&str> = Scenario::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(names, all, "the report lists every scenario");
    for scenario in &report.scenarios {
        let name = &scenario.name;
        assert_eq!(scenario.frames, FRAMES, "{name} ran every frame");
        assert!(scenario.frame_us.p50 > 0.0, "{name} timed its frames");
        let phases = scenario.phase_mean_us;
        assert!(phases.style > 0.0, "{name} timed style: {phases:?}");
        assert!(phases.layout > 0.0, "{name} timed layout: {phases:?}");
        assert!(phases.paint > 0.0, "{name} timed paint: {phases:?}");
        assert!(phases.present > 0.0, "{name} timed present: {phases:?}");
    }
}

#[test]
fn the_shell_draws_into_the_offscreen_target() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut rig = Rig::open(None, &gpu);
    for _ in 0..3 {
        support::host_frame(&mut rig.app);
    }
    let pixels = {
        let world = &rig.app.world;
        let target = world.resource::<FrameTarget>();
        assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
        let textures = world.resource::<TextureStore>();
        let texture = textures
            .texture(target.texture)
            .expect("the frame target has a texture");
        pollster::block_on(acacia_gpu::read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT))
    };
    rig.close();
    let colors: BTreeSet<&[u8; 4]> = pixels.as_chunks::<4>().0.iter().collect();
    assert!(
        colors.len() > 16,
        "the shell's panels and text fill the target, not one clear color: {} colors",
        colors.len()
    );
}
