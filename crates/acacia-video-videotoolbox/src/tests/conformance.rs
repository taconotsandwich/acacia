//! VideoToolbox against the shared decode conformance evidence.
//!
//! The suite, the fixtures, and the rav1d references all come from
//! `acacia-video-fixtures`, so this module contributes a registry that can
//! reach Apple hardware and nothing else. What it must never do is soften the
//! judgement: a host that cannot run the backend produces named not-run rows,
//! and a host that can must measure every fixture the backend accepts.

use std::sync::Arc;

use acacia_video::decode::av1::Av1Backend;
use acacia_video::{BackendId, BackendRegistry, DecodeBackend};
use acacia_video_fixtures::conformance::{
    BACKEND_TOLERANCES, BackendRun, ConformanceSuite, RAV1D_BACKEND_NAME, committed_fixtures,
};

use super::backend;

/// Judge VideoToolbox over every committed fixture, or say why it could not.
///
/// The registry is built here rather than taken from
/// [`acacia_video::default_registry`] on purpose. VideoToolbox is off by
/// default until its evidence exists, and evidence produced by turning it on
/// in the shipping registry would be evidence about a different registry than
/// the one that ships.
fn run() -> Option<BackendRun> {
    run_forcing(BackendId::VideoToolbox)
}

/// Judge one backend of the hardware-carrying registry over every fixture.
///
/// The registry is built here rather than taken from
/// [`acacia_video::default_registry`] on purpose. VideoToolbox is off by
/// default until its evidence exists, and evidence produced by turning it on
/// in the shipping registry would be evidence about a different registry than
/// the one that ships.
fn run_forcing(forced: BackendId) -> Option<BackendRun> {
    let hardware = backend()?;
    let registry = BackendRegistry::new(vec![
        hardware,
        Arc::new(Av1Backend) as Arc<dyn DecodeBackend>,
    ])
    .expect("VideoToolbox ahead of the terminal software backend is a valid registry");
    let suite = ConformanceSuite::new(&registry, BACKEND_TOLERANCES);
    let fixtures = committed_fixtures();
    Some(BackendRun {
        backend: forced,
        verdicts: fixtures
            .iter()
            .map(|fixture| suite.run(forced.as_str(), fixture))
            .collect(),
    })
}

#[test]
fn videotoolbox_conforms_on_every_fixture_it_accepts_and_names_the_ones_it_declines() {
    let Some(run) = run() else {
        println!(
            "backend videotoolbox: not run over the committed fixtures: this target builds no \
             VideoToolbox backend"
        );
        return;
    };

    for verdict in &run.verdicts {
        println!("{verdict}");
    }
    println!("{run}");

    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    if let Some(reason) = run.not_run_reason() {
        println!("backend videotoolbox measured nothing on this host: {reason}");
        return;
    }

    for verdict in &run.verdicts {
        if let Some(reason) = verdict.not_run_reason() {
            assert!(
                !reason.trim().is_empty(),
                "{verdict}: a fixture VideoToolbox did not run must say why"
            );
        }
    }
    assert!(
        run.passed() > 0,
        "VideoToolbox opened on this host yet supplied no positive evidence"
    );
}

/// The tolerance the table declares must be the number this host measured.
///
/// Kept apart from the row-by-row judgement above because it is the assertion
/// that stops a borrowed or aspirational number from standing in for a
/// measurement. It runs only where the `apple-hardware-av1-decoder` probe
/// found the decoder, so measuring nothing there fails rather than agreeing
/// with whatever the table happens to hold.
#[test]
#[ignore = "requires the apple-hardware-av1-decoder capability"]
fn the_declared_videotoolbox_tolerance_is_the_delta_this_hardware_measured() {
    let run = run().expect(
        "requires the apple-hardware-av1-decoder capability: this target builds no VideoToolbox \
         backend",
    );
    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    let measured = run.measured_max_delta().unwrap_or_else(|| {
        panic!(
            "requires the apple-hardware-av1-decoder capability: videotoolbox measured nothing, {}",
            run.not_run_reason()
                .unwrap_or("every committed fixture was a refusal")
        )
    });
    println!("derived tolerance for videotoolbox: {measured}");

    let declared = BACKEND_TOLERANCES
        .iter()
        .find(|tolerance| tolerance.backend == BackendId::VideoToolbox)
        .expect("the shared table declares a VideoToolbox tolerance");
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
/// past VideoToolbox, so a registry that only works because the hardware
/// happens to accept everything fails here rather than in front of a user
/// whose machine refused it.
#[test]
fn the_software_backend_decodes_the_same_fixtures_when_selection_skips_the_hardware_one() {
    let Some(run) = run_forcing(BackendId::Av1Software) else {
        println!(
            "backend {RAV1D_BACKEND_NAME} behind videotoolbox: not run over the committed \
             fixtures: this target builds no VideoToolbox backend to fall back from"
        );
        return;
    };

    for verdict in &run.verdicts {
        println!("{verdict}");
    }
    println!("{run}");

    let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(
        run.passed(),
        committed_fixtures().len(),
        "the terminal backend is compiled in, so skipping the hardware one must decode \
         everything rather than declining"
    );
    assert!(
        run.not_run_reason().is_none(),
        "the terminal backend produced a not-run row while it was the forced selection"
    );
}
