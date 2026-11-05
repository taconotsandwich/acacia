//! The suite run over the media this repository ships.
//!
//! These tests are the evidence. They print one row per backend so the number
//! a tolerance is derived from is readable in the harness log rather than only
//! asserted here.

use std::collections::{BTreeMap, BTreeSet};

use acacia_video::{BackendId, default_registry};

use crate::conformance::{
    BACKEND_TOLERANCES, BackendTolerance, ConformanceVerdict, RAV1D_BACKEND_NAME,
    committed_fixtures, run_every_backend,
};

const MANIFEST: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/manifest.json");

#[test]
fn every_backend_the_decode_contract_names_produces_a_row_and_none_of_them_is_a_silent_pass() {
    let registry = default_registry().expect("the shipping decode registry builds");
    let fixtures = committed_fixtures();
    let compiled_in = registry.ids().into_iter().collect::<BTreeSet<_>>();
    let runs = run_every_backend(registry, &fixtures, BACKEND_TOLERANCES);

    for run in &runs {
        println!("{run}");
    }

    assert_eq!(
        runs.iter().map(|run| run.backend).collect::<Vec<_>>(),
        BackendId::ALL.to_vec(),
        "the suite must judge every backend the contract names, not a chosen few"
    );
    for run in &runs {
        let failures = run.failures().map(ToString::to_string).collect::<Vec<_>>();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        if compiled_in.contains(&run.backend) {
            assert_eq!(
                run.passed(),
                fixtures.len(),
                "backend {} is compiled in and must be measured on every fixture, not skipped",
                run.backend
            );
            assert!(
                run.not_run_reason().is_none(),
                "backend {} is compiled in yet produced a not-run row",
                run.backend
            );
        } else {
            let reason = run.not_run_reason().unwrap_or_else(|| {
                panic!(
                    "backend {} is not compiled in and must say so on every fixture",
                    run.backend
                )
            });
            assert!(
                !reason.trim().is_empty(),
                "backend {} was not run for no stated reason",
                run.backend
            );
            assert_eq!(
                run.passed(),
                0,
                "backend {} was not run yet claims passes",
                run.backend
            );
        }
    }
}

#[test]
fn rav1d_measures_a_zero_maximum_sample_delta_and_that_is_the_tolerance_the_table_declares() {
    let registry = default_registry().expect("the shipping decode registry builds");
    let fixtures = committed_fixtures();
    let runs = run_every_backend(registry, &fixtures, BACKEND_TOLERANCES);
    let rav1d = runs
        .iter()
        .find(|run| run.backend.as_str() == RAV1D_BACKEND_NAME)
        .expect("the software backend has a row");

    let measured = rav1d
        .measured_max_delta()
        .expect("the software backend measured at least one fixture");
    println!("derived tolerance for {RAV1D_BACKEND_NAME}: {measured}");

    assert_eq!(
        measured, 0,
        "rav1d records these references, so reproducing them is not approximate"
    );
    assert_eq!(
        declared_tolerance(BackendId::Av1Software).max_sample_delta,
        measured,
        "the declared tolerance must be the number this suite measured"
    );
}

#[test]
fn every_declared_tolerance_carries_the_derivation_that_justifies_it() {
    for tolerance in BACKEND_TOLERANCES {
        assert!(
            !tolerance.derivation.trim().is_empty(),
            "backend {} states a tolerance with no derivation beside it",
            tolerance.backend
        );
    }
    let declared = BACKEND_TOLERANCES
        .iter()
        .map(|tolerance| tolerance.backend)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        declared.len(),
        BACKEND_TOLERANCES.len(),
        "a backend may declare one tolerance, not several"
    );
}

#[test]
fn the_catalog_runs_every_fixture_the_manifest_records_with_the_expectation_it_records() {
    let manifest = manifest_expectations();
    let catalogued = committed_fixtures()
        .iter()
        .map(|fixture| (fixture.name().to_owned(), fixture.expects_refusal()))
        .collect::<BTreeMap<_, _>>();

    assert_eq!(
        catalogued.keys().collect::<Vec<_>>(),
        manifest.keys().collect::<Vec<_>>(),
        "the catalog and the provenance manifest must cover the same media"
    );
    assert_eq!(
        catalogued, manifest,
        "a fixture without a stored reference is one the reference decoder refuses"
    );
    assert!(
        manifest.values().any(|refuses| *refuses),
        "the manifest is expected to carry media the reference decoder refuses"
    );
}

#[test]
fn media_the_reference_decoder_refuses_is_refused_rather_than_skipped() {
    let registry = default_registry().expect("the shipping decode registry builds");
    let fixtures = committed_fixtures();
    let runs = run_every_backend(registry, &fixtures, BACKEND_TOLERANCES);
    let rav1d = runs
        .iter()
        .find(|run| run.backend.as_str() == RAV1D_BACKEND_NAME)
        .expect("the software backend has a row");
    let refused = fixtures
        .iter()
        .filter(|fixture| fixture.expects_refusal())
        .map(|fixture| fixture.name().to_owned())
        .collect::<BTreeSet<_>>();

    for verdict in &rav1d.verdicts {
        let expected_refusal = refused.contains(verdict.fixture());
        let refused_row = matches!(verdict, ConformanceVerdict::Rejected { .. });
        assert_eq!(expected_refusal, refused_row, "{verdict}");
        if refused_row {
            println!("{verdict}");
        }
    }
}

fn declared_tolerance(backend: BackendId) -> &'static BackendTolerance {
    BACKEND_TOLERANCES
        .iter()
        .find(|tolerance| tolerance.backend == backend)
        .unwrap_or_else(|| panic!("backend {backend} declares a tolerance"))
}

/// Fixture filename to "the manifest records no decoded reference for it".
///
/// Parsed from the committed manifest text rather than from the generator, so
/// a reference dropped from the manifest without being dropped from the
/// catalog is a test failure instead of a quietly narrower suite.
fn manifest_expectations() -> BTreeMap<String, bool> {
    let manifest = std::str::from_utf8(MANIFEST).expect("fixture manifest is valid UTF-8");
    let mut expectations = BTreeMap::new();
    let mut inside_fixtures = false;
    let mut current = None;
    for line in manifest.lines() {
        if line == "  \"fixtures\": [" {
            inside_fixtures = true;
            continue;
        }
        if !inside_fixtures {
            continue;
        }
        if line == "  ]," {
            break;
        }
        if let Some(value) = quoted_value(line, "      \"file\": ") {
            current = Some(value.to_owned());
        } else if line == "      \"reference\": {" {
            let file = current
                .take()
                .expect("a reference follows its fixture file");
            expectations.insert(file, false);
        } else if line == "      \"reference\": null," {
            let file = current.take().expect("a null reference follows its file");
            expectations.insert(file, true);
        }
    }
    assert!(
        !expectations.is_empty(),
        "the manifest lists at least one fixture"
    );
    assert!(
        current.is_none(),
        "every manifest fixture states whether it has a reference"
    );
    expectations
}

fn quoted_value<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let value = line.strip_prefix(prefix)?.strip_suffix(',')?;
    value.strip_prefix('"')?.strip_suffix('"')
}
