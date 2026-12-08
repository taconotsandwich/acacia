//! The suite driven by a decoder whose output the test writes.
//!
//! Every case here is a way a backend can be wrong. A suite that passes them
//! all by passing everything would be worthless, so each asserts what the
//! verdict says and not only that it failed.

use acacia_video::{BackendId, FramePayload};

use crate::conformance::{
    BACKEND_TOLERANCES, BackendTolerance, ConformanceSuite, ConformanceVerdict, RAV1D_BACKEND_NAME, run_every_backend,
};

use super::{
    Script, Tail, fixture, frame, frame_at, hardware_registry, recorded_reference, registry, rejecting_fixture,
    scripted_registry,
};

const VIDEOTOOLBOX_BACKEND_NAME: &str = "videotoolbox";
const VULKAN_BACKEND_NAME: &str = "vulkan";
/// A backend the shipping tolerance table names no measurement for.
const WEBCODECS_BACKEND_NAME: &str = "webcodecs";

#[test]
fn a_deliberately_perturbed_reference_makes_the_suite_fail_and_the_failure_names_the_fixture_the_backend_the_plane_and_the_pixel_count_that_differed()
 {
    let actual = frame(41);
    let mut perturbed = actual.clone();
    let FramePayload::Yuv420Planar(planes) = &mut perturbed.payload else {
        panic!("scripted frame uses planar YUV");
    };
    planes.y[2] = planes.y[2].wrapping_add(1);
    let reference = recorded_reference(vec![perturbed]);
    let registry = registry(Script::frames(vec![actual]));
    let fixture = fixture("perturbed.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }));
    assert!(report.contains("fixture perturbed.webm"), "{report}");
    assert!(report.contains("backend av1-software"), "{report}");
    assert!(report.contains("plane Y"), "{report}");
    assert!(report.contains("1 pixel differed"), "{report}");
}

#[test]
fn a_fixture_whose_frame_count_differs_by_one_fails_on_count_rather_than_on_pixels_and_says_so() {
    let reference = recorded_reference(vec![frame(12)]);
    let registry = registry(Script::frames(vec![frame(12), frame(99)]));
    let fixture = fixture("wrong-count.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }));
    assert!(report.contains("frame count differed"), "{report}");
    assert!(report.contains("expected 1, decoded 2"), "{report}");
    assert!(!report.contains("plane"), "{report}");
}

#[test]
fn a_backend_that_declines_to_open_a_fixture_is_reported_as_declined_with_the_reason_not_as_a_pixel_mismatch() {
    let reference = recorded_reference(vec![frame(7)]);
    let registry = registry(Script::refusing("scripted decoder is unavailable"));
    let fixture = fixture("declined.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Declined { .. }));
    assert_eq!(
        verdict.not_run_reason(),
        Some("failed to open: unsupported video format: scripted decoder is unavailable")
    );
    assert!(report.contains("scripted decoder is unavailable"), "{report}");
    assert!(!report.contains("pixel"), "{report}");
}

#[test]
fn a_decoder_that_hands_back_a_frame_after_saying_the_stream_ended_fails_on_end_of_stream() {
    let reference = recorded_reference(vec![frame(3)]);
    let registry = registry(Script::frames(vec![frame(3)]).with_tail(Tail::FrameAfterEnd(Box::new(frame(3)))));
    let fixture = fixture("resurrecting.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(
        report.contains("after end of stream produced another frame"),
        "{report}"
    );
}

#[test]
fn a_decoder_that_errors_once_the_stream_has_already_ended_fails_on_end_of_stream() {
    let reference = recorded_reference(vec![frame(3)]);
    let registry = registry(Script::frames(vec![frame(3)]).with_tail(Tail::ErrorAfterEnd("drained twice".to_owned())));
    let fixture = fixture("unstable-end.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(report.contains("after end of stream failed"), "{report}");
    assert!(report.contains("drained twice"), "{report}");
}

#[test]
fn frames_that_arrive_out_of_presentation_order_fail_on_order_rather_than_on_timestamps() {
    let ordered = vec![frame_at(10, 0.0), frame_at(20, 1.0)];
    let reference = recorded_reference(ordered);
    let registry = registry(Script::frames(vec![frame_at(20, 1.0), frame_at(10, 0.0)]));
    let fixture = fixture("out-of-order.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(report.contains("presentation order broke"), "{report}");
}

#[test]
fn a_backend_that_decodes_media_the_reference_decoder_refuses_fails_rather_than_passing_quietly() {
    let registry = registry(Script::frames(vec![frame(5)]));
    let fixture = rejecting_fixture("malformed.webm");

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(
        report.contains("decoded 1 frames from media the reference decoder refuses"),
        "{report}"
    );
}

#[test]
fn a_backend_that_reports_an_error_on_media_the_reference_decoder_refuses_is_a_pass_that_keeps_the_error() {
    let registry = registry(Script::frames(Vec::new()).with_tail(Tail::Error("read packet: eof".to_owned())));
    let fixture = rejecting_fixture("malformed.webm");

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(verdict.passed(), "{report}");
    assert!(matches!(verdict, ConformanceVerdict::Rejected { .. }));
    assert!(report.contains("read packet: eof"), "{report}");
}

#[test]
fn a_backend_missing_from_the_registry_produces_a_not_run_row_on_every_fixture_naming_why() {
    let reference = recorded_reference(vec![frame(1)]);
    let registry = registry(Script::frames(vec![frame(1)]));
    let fixtures = vec![fixture("only.webm", reference)];

    let runs = run_every_backend(&registry, &fixtures, BACKEND_TOLERANCES);
    let absent = runs
        .iter()
        .find(|run| run.backend == BackendId::VideoToolbox)
        .expect("the contract names videotoolbox whether or not it is built");

    assert_eq!(
        runs.iter().map(|run| run.backend).collect::<Vec<_>>(),
        BackendId::ALL.to_vec()
    );
    assert_eq!(absent.passed(), 0);
    assert_eq!(
        absent.not_run_reason(),
        Some("backend videotoolbox is not compiled into this build")
    );
    assert!(
        absent
            .to_string()
            .contains("not run over 1 fixtures: backend videotoolbox is not compiled"),
        "{absent}"
    );
}

/// Hostile media refused by a machine with no decoder is not evidence.
///
/// A fixture that exists to be refused is the one case where a decline counts
/// as a pass, so a backend whose device is missing would otherwise collect
/// three correct refusals on any host and report itself partly validated. The
/// row has to say the backend never ran.
#[test]
fn a_backend_whose_device_is_absent_is_not_credited_with_refusing_media_it_never_read() {
    let registry = scripted_registry(
        BackendId::Vulkan,
        Script::without_device("the renderer owns no Vulkan instance here"),
        Script::refusing("rav1d refuses this clip"),
    );
    let fixture = rejecting_fixture("damaged.webm");

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(VULKAN_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Absent { .. }), "{report}");
    assert!(!verdict.passed(), "{report}");
    assert_eq!(
        verdict.not_run_reason(),
        Some("unavailable on this device: the renderer owns no Vulkan instance here")
    );
}

/// A backend that read the clip and refused it is still credited.
///
/// The companion to the case above: the distinction being drawn is between a
/// missing device and a refusal, so a refusal that came from a present backend
/// has to keep counting or the fix would have traded one wrong answer for
/// another.
#[test]
fn a_present_backend_that_refuses_hostile_media_still_passes_the_fixture_that_exists_to_be_refused() {
    let registry = scripted_registry(
        BackendId::Vulkan,
        Script::refusing("the bitstream ended inside a frame"),
        Script::refusing("rav1d refuses this clip"),
    );
    let fixture = rejecting_fixture("truncated.webm");

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(VULKAN_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Rejected { .. }), "{report}");
    assert!(verdict.passed(), "{report}");
    assert!(report.contains("the bitstream ended inside a frame"), "{report}");
}

#[test]
fn a_backend_in_the_registry_with_no_recorded_tolerance_fails_instead_of_borrowing_another_backends() {
    let reference = recorded_reference(vec![frame(1)]);
    let registry = scripted_registry(
        BackendId::WebCodecs,
        Script::frames(vec![frame(1)]),
        Script::frames(vec![frame(1)]),
    );
    let fixture = fixture("hardware.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(WEBCODECS_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(
        report.contains("backend webcodecs has no measured pixel tolerance"),
        "{report}"
    );
}

#[test]
fn a_backend_within_its_declared_tolerance_passes_and_reports_the_delta_it_actually_measured() {
    const TOLERANCES: &[BackendTolerance] = &[
        BackendTolerance {
            backend: BackendId::Av1Software,
            max_sample_delta: 0,
            derivation: "records the references",
        },
        BackendTolerance {
            backend: BackendId::VideoToolbox,
            max_sample_delta: 2,
            derivation: "scripted for this test",
        },
    ];

    let reference = recorded_reference(vec![frame(40)]);
    // One sample short of the reference by one, which is inside a tolerance of
    // two and must still be reported as the one it is.
    let mut near = frame(40);
    let FramePayload::Yuv420Planar(planes) = &mut near.payload else {
        panic!("scripted frame uses planar YUV");
    };
    planes.y[1] = planes.y[1].wrapping_sub(1);
    let registry = hardware_registry(Script::frames(vec![near]), Script::frames(vec![frame(40)]));
    let fixture = fixture("within-tolerance.webm", reference);

    let verdict = ConformanceSuite::new(&registry, TOLERANCES).run(VIDEOTOOLBOX_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(verdict.passed(), "{report}");
    assert_eq!(verdict.measured_max_delta(), Some(1));
    assert!(
        report.contains("measured maximum sample delta 1 within tolerance 2"),
        "{report}"
    );
}

#[test]
fn a_backend_beyond_its_declared_tolerance_fails_and_the_failure_states_the_worst_sample() {
    const TOLERANCES: &[BackendTolerance] = &[
        BackendTolerance {
            backend: BackendId::Av1Software,
            max_sample_delta: 0,
            derivation: "records the references",
        },
        BackendTolerance {
            backend: BackendId::VideoToolbox,
            max_sample_delta: 1,
            derivation: "scripted for this test",
        },
    ];

    let reference = recorded_reference(vec![frame(40)]);
    let mut far = frame(40);
    let FramePayload::Yuv420Planar(planes) = &mut far.payload else {
        panic!("scripted frame uses planar YUV");
    };
    planes.y[1] = planes.y[1].wrapping_add(9);
    let registry = hardware_registry(Script::frames(vec![far]), Script::frames(vec![frame(40)]));
    let fixture = fixture("beyond-tolerance.webm", reference);

    let verdict = ConformanceSuite::new(&registry, TOLERANCES).run(VIDEOTOOLBOX_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(
        report.contains("differed beyond tolerance 1, the worst by 9"),
        "{report}"
    );
}

#[test]
fn mirrored_display_geometry_mismatch_fails_with_geometry_reason() {
    let expected = frame(20);
    let mut actual = frame(20);
    actual.geometry.mirrored = true;
    let reference = recorded_reference(vec![expected]);
    let registry = registry(Script::frames(vec![actual]));
    let fixture = fixture("mirrored-mismatch.webm", reference);

    let verdict = ConformanceSuite::new(&registry, BACKEND_TOLERANCES).run(RAV1D_BACKEND_NAME, &fixture);
    let report = verdict.to_string();

    assert!(matches!(verdict, ConformanceVerdict::Failed { .. }), "{report}");
    assert!(report.contains("display geometry differed"), "{report}");
}
