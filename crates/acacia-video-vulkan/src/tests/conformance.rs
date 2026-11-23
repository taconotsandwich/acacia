//! Vulkan against the shared decode conformance evidence.
//!
//! The suite, the fixtures, and the rav1d references all come from
//! `acacia-video-fixtures`, so this module contributes a registry that can
//! reach the renderer's Vulkan device and nothing else. On a host whose device
//! carries no AV1 decode capability every fixture becomes a named decline
//! rather than a skip, which is the difference between evidence that this
//! backend was not run and silence.

use std::sync::Arc;

use acacia_gpu::GpuDevice;
use acacia_video::decode::av1::Av1Backend;
use acacia_video::decode::registry::{BackendId, BackendRegistry, DecodeBackend};
use acacia_video_fixtures::conformance::{
    BACKEND_TOLERANCES, BackendRun, ConformanceSuite, RAV1D_BACKEND_NAME, committed_fixtures,
};

use super::gpu_or_skip;
use crate::VulkanBackend;

/// Judge one backend of the hardware-carrying registry over every fixture.
///
/// The registry is built here rather than taken from
/// [`acacia_video::default_registry`] on purpose. The default registry is
/// process-wide and its hardware list is installed once, by the runtime, so a
/// test that installed into it would take that one slot from every other test
/// in the process. This one holds the same two backends in the order the
/// runtime installs them on Linux.
fn run_forcing(device: &GpuDevice, forced: BackendId) -> BackendRun {
    let registry = BackendRegistry::new(vec![
        Arc::new(VulkanBackend::new(device)) as Arc<dyn DecodeBackend>,
        Arc::new(Av1Backend) as Arc<dyn DecodeBackend>,
    ])
    .expect("Vulkan ahead of the terminal software backend is a valid registry");
    let suite = ConformanceSuite::new(&registry, BACKEND_TOLERANCES);
    BackendRun {
        backend: forced,
        verdicts: committed_fixtures()
            .iter()
            .map(|fixture| suite.run(forced.as_str(), fixture))
            .collect(),
    }
}

#[test]
fn vulkan_conforms_on_every_fixture_it_accepts_and_names_the_ones_it_declines() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let run = run_forcing(device, BackendId::Vulkan);
    for verdict in &run.verdicts {
        println!("{verdict}");
    }
    println!("{run}");

    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    if let Some(reason) = run.not_run_reason() {
        println!("backend vulkan measured nothing on this host: {reason}");
        return;
    }
    for verdict in &run.verdicts {
        if let Some(reason) = verdict.not_run_reason() {
            assert!(
                !reason.trim().is_empty(),
                "{verdict}: a fixture Vulkan did not run must say why"
            );
        }
    }
}

/// The tolerance the table declares must be the number this host measured.
///
/// Kept apart from the row-by-row judgement above because it is the assertion
/// that stops a borrowed or aspirational number from standing in for a
/// measurement. It runs only where the `vulkan-av1-decoder` probe found the
/// decoder, so measuring nothing there fails rather than agreeing with
/// whatever the table happens to hold.
#[test]
#[ignore = "requires the vulkan-av1-decoder capability"]
fn the_declared_vulkan_tolerance_is_the_delta_this_hardware_measured() {
    let device = gpu_or_skip().expect("requires the vulkan-av1-decoder capability: no native Vulkan device");
    let run = run_forcing(device, BackendId::Vulkan);
    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    let measured = run.measured_max_delta().unwrap_or_else(|| {
        panic!(
            "requires the vulkan-av1-decoder capability: vulkan measured nothing, {}",
            run.not_run_reason()
                .unwrap_or("this device decoded no committed fixture")
        )
    });
    println!("derived tolerance for vulkan: {measured}");

    let declared = BACKEND_TOLERANCES
        .iter()
        .find(|tolerance| tolerance.backend == BackendId::Vulkan)
        .expect("the shared table declares a Vulkan tolerance");
    assert_eq!(
        declared.max_sample_delta, measured,
        "the declared tolerance must be the number this suite measured on this hardware"
    );
}

/// The software backend still decodes when hardware is present but refused.
///
/// Falling back is the property that makes a hardware backend safe to enable,
/// and it is not the same property as the hardware backend being correct. This
/// runs the identical suite over the identical registry with selection forced
/// past Vulkan, so a registry that only works because the hardware happens to
/// accept everything fails here rather than in front of a user whose device
/// refused it.
#[test]
fn the_software_backend_decodes_the_same_fixtures_when_selection_skips_the_hardware_one() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let run = run_forcing(device, BackendId::Av1Software);
    for verdict in &run.verdicts {
        println!("{verdict}");
    }
    println!("{run}");

    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(
        run.passed(),
        committed_fixtures().len(),
        "the terminal backend is compiled in, so skipping the hardware one must decode everything \
         rather than declining"
    );
    assert!(
        run.not_run_reason().is_none(),
        "the terminal backend produced a not-run row while it was the forced selection"
    );
    println!("backend {RAV1D_BACKEND_NAME} behind vulkan: fallback exercised, not assumed");
}
