use super::*;

#[test]
fn pixel_tolerance_counts_pixels_and_includes_alpha() {
    let before = RgbaImage::from_pixel(2, 1, image::Rgba([10, 20, 30, 255]));
    let mut after = before.clone();
    after.get_pixel_mut(0, 0)[0] += 2;
    after.get_pixel_mut(1, 0)[3] -= 3;
    assert_eq!(difference(&before, &after, 2).unwrap().0, 0.5);
    assert_eq!(difference(&before, &after, 3).unwrap().0, 0.0);
    assert!(difference(&before, &RgbaImage::new(1, 1), 255).is_err());
}

#[test]
fn png_comparison_retains_review_evidence_and_updates_only_explicitly() {
    let project = tempfile::tempdir().unwrap();
    let make = |name: &str, update| {
        crate::evidence::Evidence::new(project.path().join(name), project.path(), "render-case", update).unwrap()
    };
    let expected = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
    let tolerance = Some(ImageTolerance::default());
    assert!(
        make("missing", false)
            .capture_image("camera", &expected, tolerance)
            .is_err()
    );
    assert!(!project.path().join("tests").exists());
    make("update", true)
        .capture_image("camera", &expected, tolerance)
        .unwrap();
    let actual = RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]));
    let mut failed = make("failed", false);
    let failure = failed.capture_image("camera", &actual, tolerance).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Assertion);
    for suffix in ["actual", "expected", "diff"] {
        let path = failed.root.join("images").join(format!("camera.{suffix}.png"));
        assert!(failed.artifacts.contains(&path.to_string_lossy().into_owned()));
        assert_eq!(image::open(path).unwrap().into_rgba8().dimensions(), (2, 2));
    }
    make("unchanged", false)
        .capture_image("camera", &expected, tolerance)
        .unwrap();
}

#[test]
fn difference_divides_changed_count_by_total_pixel_area() {
    let before = RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
    let mut after = before.clone();
    after.get_pixel_mut(0, 0)[0] += 3;
    assert_eq!(difference(&before, &after, 2).unwrap().0, 0.25);
}
