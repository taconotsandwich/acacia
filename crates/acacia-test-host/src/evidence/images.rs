use std::path::{Component, Path};

use acacia_test::{FailureKind, ImageTolerance, TestFailure};
use image::RgbaImage;

impl super::Evidence {
    pub fn capture_image(
        &mut self,
        name: &str,
        pixels: &RgbaImage,
        compare: Option<ImageTolerance>,
    ) -> Result<(), TestFailure> {
        if name.is_empty()
            || Path::new(name)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(TestFailure::assertion(
                "image names must be relative paths without parent components",
            ));
        }
        if let Some(tolerance) = compare {
            tolerance.validate().map_err(TestFailure::assertion)?;
        }
        let actual = self.root.join("images").join(format!("{name}.actual.png"));
        if self.store.exists(&actual) {
            return Err(TestFailure::assertion(format!(
                "image name was used more than once: {name}"
            )));
        }
        write_image(self.store.as_ref(), &actual, pixels)?;
        self.artifacts.push(actual.to_string_lossy().into_owned());
        let Some(tolerance) = compare else {
            return Ok(());
        };
        let baseline = self.snapshots.baseline(&format!("{name}.png"));
        if self.snapshots.updating() {
            self.snapshots.prepare_baseline(&baseline)?;
            write_image(self.store.as_ref(), &baseline, pixels)?;
            return Ok(());
        }
        self.snapshots.validate_baseline(&baseline)?;
        if !self.store.exists(&baseline) {
            return Err(TestFailure::assertion(format!("image baseline is missing: {}; review the actual image, then run --update-baselines", baseline.display())));
        }
        let expected =
            image::load_from_memory(&self.store.read(&baseline).map_err(infrastructure)?)
                .map_err(infrastructure)?
                .into_rgba8();
        let expected_path = self
            .root
            .join("images")
            .join(format!("{name}.expected.png"));
        write_image(self.store.as_ref(), &expected_path, &expected)?;
        self.artifacts
            .push(expected_path.to_string_lossy().into_owned());
        let (ratio, diff) = difference(&expected, pixels, tolerance.channel_delta)?;
        if ratio <= tolerance.changed_pixel_ratio {
            return Ok(());
        }
        let path = self.root.join("images").join(format!("{name}.diff.png"));
        write_image(self.store.as_ref(), &path, &diff)?;
        self.artifacts.push(path.to_string_lossy().into_owned());
        let mut failure = TestFailure::assertion(format!(
            "image {name:?}: changed pixel ratio {ratio:.6} exceeds {:.6}",
            tolerance.changed_pixel_ratio
        ));
        failure.expected = Some(Box::new(
            serde_json::json!({"maximum_changed_pixel_ratio": tolerance.changed_pixel_ratio, "channel_delta": tolerance.channel_delta}),
        ));
        failure.actual = Some(Box::new(serde_json::json!({"changed_pixel_ratio": ratio})));
        Err(failure)
    }
}

fn write_image(
    store: &dyn super::EvidenceStore,
    path: &Path,
    pixels: &RgbaImage,
) -> Result<(), TestFailure> {
    store
        .create_dir_all(path.parent().expect("image has a parent"))
        .map_err(infrastructure)?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    pixels
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(infrastructure)?;
    store.write(path, bytes.get_ref()).map_err(infrastructure)
}

fn difference(
    expected: &RgbaImage,
    actual: &RgbaImage,
    channel_delta: u8,
) -> Result<(f64, RgbaImage), TestFailure> {
    if expected.dimensions() != actual.dimensions() || actual.is_empty() {
        return Err(TestFailure::assertion(format!(
            "image dimensions differ: expected {:?}, actual {:?}",
            expected.dimensions(),
            actual.dimensions()
        )));
    }
    let mut changed = 0_u64;
    let mut diff = RgbaImage::new(actual.width(), actual.height());
    for ((before, after), output) in expected
        .pixels()
        .zip(actual.pixels())
        .zip(diff.pixels_mut())
    {
        let delta =
            std::array::from_fn::<_, 4, _>(|channel| before[channel].abs_diff(after[channel]));
        if delta.iter().any(|delta| *delta > channel_delta) {
            changed += 1;
        }
        *output = image::Rgba([delta[0], delta[1], delta[2].max(delta[3]), 255]);
    }
    Ok((
        changed as f64 / (u64::from(actual.width()) * u64::from(actual.height())) as f64,
        diff,
    ))
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}

#[cfg(test)]
mod tests {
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
            crate::evidence::Evidence::new(
                project.path().join(name),
                project.path(),
                "render-case",
                update,
            )
            .unwrap()
        };
        let expected = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        let tolerance = Some(ImageTolerance::default());
        assert!(make("missing", false)
            .capture_image("camera", &expected, tolerance)
            .is_err());
        assert!(!project.path().join("tests").exists());
        make("update", true)
            .capture_image("camera", &expected, tolerance)
            .unwrap();
        let actual = RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]));
        let mut failed = make("failed", false);
        let failure = failed
            .capture_image("camera", &actual, tolerance)
            .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Assertion);
        for suffix in ["actual", "expected", "diff"] {
            let path = failed
                .root
                .join("images")
                .join(format!("camera.{suffix}.png"));
            assert!(failed
                .artifacts
                .contains(&path.to_string_lossy().into_owned()));
            assert_eq!(image::open(path).unwrap().into_rgba8().dimensions(), (2, 2));
        }
        make("unchanged", false)
            .capture_image("camera", &expected, tolerance)
            .unwrap();
    }
}
