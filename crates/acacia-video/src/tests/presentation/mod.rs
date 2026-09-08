use super::*;

/// The picture coordinates the two opposite corners of the box map to.
///
/// The fit is diagonal -- it scales and offsets each axis on its own, and only
/// the media's own rotation makes the transform anything else -- so the two
/// corners describe all four.
fn corners(transform: [f32; 6]) -> [[f32; 2]; 2] {
    let [sx, _, _, sy, ox, oy] = transform;
    [[ox, oy], [sx + ox, sy + oy]]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn a_box_the_shape_of_the_picture_needs_no_fit_at_all() {
    let box_size = [320.0, 180.0];
    let picture = [1280.0, 720.0];

    for fit in [VideoFit::Contain, VideoFit::Cover, VideoFit::Stretch] {
        let mut presentation = VideoPresentation::default();
        presentation.set_fit(fit);
        let [min, max] = corners(presentation.fit_transform(picture, box_size));
        assert!(
            close(min[0], 0.0) && close(min[1], 0.0) && close(max[0], 1.0) && close(max[1], 1.0),
            "{fit:?} moved a picture that already fit exactly"
        );
    }
}

/// The bars are the picture coordinate leaving the unit square, which the
/// shader draws as nothing. A 16:9 clip in a square box is bordered top and
/// bottom, so the vertical coordinate runs past both ends and the horizontal
/// one does not.
#[test]
fn contain_leaves_the_box_on_the_axis_that_runs_out_first() {
    let presentation = VideoPresentation::default();

    let [min, max] = corners(presentation.fit_transform([1280.0, 720.0], [400.0, 400.0]));
    assert!(close(min[0], 0.0) && close(max[0], 1.0), "no crop across");
    assert!(min[1] < 0.0 && max[1] > 1.0, "bars above and below");
    assert!(
        close(min[1], -(max[1] - 1.0)),
        "centred, so the bars match: {min:?} {max:?}"
    );
}

/// Cover is the same question with the other answer: the picture overflows, so
/// every coordinate stays inside the unit square and what is outside the box is
/// simply never sampled.
#[test]
fn cover_crops_the_axis_that_overflows_and_shows_all_of_the_other() {
    let presentation = VideoPresentation {
        fit: VideoFit::Cover,
        align: [0.5, 0.5],
        poster_when_stopped: false,
        ..Default::default()
    };

    let [min, max] = corners(presentation.fit_transform([1280.0, 720.0], [400.0, 400.0]));
    assert!(close(min[1], 0.0) && close(max[1], 1.0), "no crop down");
    assert!(min[0] > 0.0 && max[0] < 1.0, "cropped left and right");
    assert!(close(min[0], 1.0 - max[0]), "centred, so the crop is even");
}

/// The anchor moves the slack rather than the picture, so at zero the picture
/// is flush with the left and top and all of the slack is on the far side.
#[test]
fn alignment_decides_which_side_the_slack_is_on() {
    let mut presentation = VideoPresentation::default();
    presentation.set_alignment(0.0, 0.0);

    let [min, max] = corners(presentation.fit_transform([1280.0, 720.0], [400.0, 400.0]));
    assert!(close(min[1], 0.0), "flush with the top");
    assert!(max[1] > 1.0, "and all the bar below it");

    presentation.set_alignment(1.0, 1.0);
    let [min, max] = corners(presentation.fit_transform([1280.0, 720.0], [400.0, 400.0]));
    assert!(close(max[1], 1.0), "flush with the bottom");
    assert!(min[1] < 0.0, "and all the bar above it");
}

/// Native is the only fit that does not resample, so the transform has to be
/// exactly the ratio of the two sizes whichever way it falls.
#[test]
fn native_is_one_video_pixel_per_layout_pixel_either_way() {
    let presentation = VideoPresentation {
        fit: VideoFit::Native,
        align: [0.5, 0.5],
        poster_when_stopped: false,
        ..Default::default()
    };

    let smaller = presentation.fit_transform([100.0, 100.0], [400.0, 400.0]);
    assert!(close(smaller[0], 4.0), "a quarter of the box, so bordered");

    let larger = presentation.fit_transform([800.0, 800.0], [400.0, 400.0]);
    assert!(close(larger[0], 0.5), "twice the box, so cropped");
    assert!(close(larger[4], 0.25), "and centred on the crop");
}

/// Both of these describe a surface that is not on screen, and neither has a
/// fit to compute. Returning the identity is what keeps the shader from
/// dividing by nothing.
#[test]
fn a_box_or_a_picture_with_no_area_takes_the_identity() {
    let presentation = VideoPresentation::default();

    assert_eq!(
        presentation.fit_transform([1280.0, 720.0], [0.0, 400.0]),
        crate::decode::IDENTITY_TRANSFORM
    );
    assert_eq!(
        presentation.fit_transform([0.0, 0.0], [400.0, 400.0]),
        crate::decode::IDENTITY_TRANSFORM
    );
}

#[test]
fn an_alignment_the_box_has_no_reading_of_is_refused() {
    let mut presentation = VideoPresentation::default();

    presentation.set_alignment(-1.0, 4.0);
    assert_eq!(presentation.alignment(), [0.0, 1.0]);

    presentation.set_alignment(f32::NAN, f32::INFINITY);
    assert_eq!(presentation.alignment(), [0.5, 0.5], "back to centred");
}

#[test]
fn the_authored_names_are_the_css_ones() {
    assert_eq!(VideoFit::from_name("contain"), Some(VideoFit::Contain));
    assert_eq!(VideoFit::from_name("cover"), Some(VideoFit::Cover));
    assert_eq!(VideoFit::from_name("fill"), Some(VideoFit::Stretch));
    assert_eq!(VideoFit::from_name("none"), Some(VideoFit::Native));
    assert_eq!(VideoFit::from_name("sideways"), None);
}

/// The property this mirrors takes one or two components, and a percentage of
/// the slack rather than of the box.
#[test]
fn an_authored_position_reads_as_css_reads_it() {
    assert_eq!(parse_alignment("center"), Some([0.5, 0.5]));
    assert_eq!(parse_alignment("left top"), Some([0.0, 0.0]));
    assert_eq!(parse_alignment("right bottom"), Some([1.0, 1.0]));
    assert_eq!(parse_alignment("25% 75%"), Some([0.25, 0.75]));
    assert_eq!(parse_alignment("0.25 0.75"), Some([0.25, 0.75]));
    assert_eq!(parse_alignment("  left   50%  "), Some([0.0, 0.5]));
}

/// A value nobody wrote must not reach the shader, so anything unreadable is
/// refused rather than half-applied: the surface keeps the default and the
/// markup is visibly ignored.
#[test]
fn an_authored_position_that_does_not_parse_is_refused_whole() {
    assert_eq!(parse_alignment(""), None);
    assert_eq!(parse_alignment("middle"), None);
    assert_eq!(parse_alignment("0.5 sideways"), None);
    assert_eq!(parse_alignment("0.1 0.2 0.3"), None);
    assert_eq!(parse_alignment("inf"), None);
    assert_eq!(
        parse_alignment("500%"),
        Some([1.0, 1.0]),
        "clamped, not refused"
    );
}

/// The ABI sends the code rather than the name, and a code from a newer build
/// names a fit this one cannot honour.
#[test]
fn a_code_that_names_no_fit_is_refused_rather_than_rounded() {
    for fit in [
        VideoFit::Contain,
        VideoFit::Cover,
        VideoFit::Stretch,
        VideoFit::Native,
    ] {
        assert_eq!(VideoFit::from_code(fit.code()), Some(fit));
    }
    assert_eq!(VideoFit::from_code(4), None);
    assert_eq!(VideoFit::from_code(255), None);
}

/// A stop leaves a picture on the surface unless the author asks otherwise, so
/// the control is off by default and a stop looks the way it always has.
#[test]
fn a_stop_leaves_a_picture_on_the_surface_unless_asked_otherwise() {
    let mut presentation = VideoPresentation::default();
    assert!(!presentation.poster_when_stopped());

    presentation.set_poster_when_stopped(true);
    assert!(presentation.poster_when_stopped());
}
