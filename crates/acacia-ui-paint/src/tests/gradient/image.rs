use super::*;

const CLEAR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

/// A conic gradient starting at `degrees` that is opaque for its first quarter
/// turn and transparent after it: a radial fill a quarter of the way round.
fn quarter_fill(degrees: f32) -> NormalizedGradient {
    NormalizedGradient::normalize(
        GradientGeometry::Conic {
            from: UiAngle::radians(degrees.to_radians()),
            center: [0.5, 0.5],
        },
        &[
            stop(BLACK, 0.0),
            stop(BLACK, 0.25),
            stop(CLEAR, 0.25),
            stop(CLEAR, 1.0),
        ],
    )
    .expect("four stops normalize")
}

/// The alpha of the texel at `column`, `row`.
fn alpha(image: &UiGradientImage, texels: &[u8], [column, row]: [u32; 2]) -> u8 {
    texels[((row * image.size()[0] + column) * 4 + 3) as usize]
}

/// A quarter fill from up covers the quarter of the box clockwise of up, the
/// top right, and nothing else -- read at the middle of each quarter, well
/// away from the edges a ramp texel softens.
#[test]
fn a_conic_image_fills_the_sector_clockwise_of_its_start() {
    let image = UiGradientImage::new(quarter_fill(0.0), [40.0, 40.0]).expect("a box with pixels");
    let texels = image.rasterize();
    assert_eq!(texels.len(), 40 * 40 * 4);
    assert_eq!(alpha(&image, &texels, [30, 10]), 255, "top right is filled");
    assert_eq!(alpha(&image, &texels, [30, 30]), 0, "bottom right is not");
    assert_eq!(alpha(&image, &texels, [10, 30]), 0, "bottom left is not");
    assert_eq!(alpha(&image, &texels, [10, 10]), 0, "top left is not");
}

/// Turning the start turns the sector with it, which is what animating the
/// angle of a radial fill is.
#[test]
fn turning_the_start_turns_the_filled_sector() {
    let image = UiGradientImage::new(quarter_fill(180.0), [40.0, 40.0]).expect("a box with pixels");
    let texels = image.rasterize();
    assert_eq!(
        alpha(&image, &texels, [10, 30]),
        255,
        "bottom left is filled"
    );
    assert_eq!(alpha(&image, &texels, [30, 10]), 0, "top right is not");
    assert_eq!(alpha(&image, &texels, [30, 30]), 0, "bottom right is not");
}

/// The image reads its gradient exactly as the shader does: a linear one is a
/// projection onto its line, so the middle column is the middle of the ramp.
#[test]
fn a_linear_image_runs_along_its_line() {
    let gradient = NormalizedGradient::normalize(
        GradientGeometry::Linear {
            angle: UiAngle::radians(90f32.to_radians()),
        },
        &[stop(CLEAR, 0.0), stop(BLACK, 1.0)],
    )
    .expect("two stops normalize");
    let image = UiGradientImage::new(gradient, [64.0, 8.0]).expect("a box with pixels");
    let texels = image.rasterize();
    let left = alpha(&image, &texels, [0, 4]);
    let middle = alpha(&image, &texels, [32, 4]);
    let right = alpha(&image, &texels, [63, 4]);
    assert!(left < 8, "the start is clear: {left}");
    assert!(
        (120..=136).contains(&middle),
        "the middle is half: {middle}"
    );
    assert!(right > 247, "the end is opaque: {right}");
}

/// The key is every input of the pixels: the same gradient at the same size is
/// one image, and a moved angle or a resized box is another.
#[test]
fn an_image_is_identified_by_what_its_pixels_depend_on() {
    let image = |degrees, size| UiGradientImage::new(quarter_fill(degrees), size);
    assert_eq!(image(0.0, [40.0, 40.0]), image(0.0, [40.0, 40.0]));
    assert_ne!(image(0.0, [40.0, 40.0]), image(90.0, [40.0, 40.0]));
    assert_ne!(image(0.0, [40.0, 40.0]), image(0.0, [40.0, 41.0]));
}

/// A box with no pixels has no image, and a huge one is drawn at the largest
/// size an image takes rather than at its own.
#[test]
fn an_image_is_sized_by_its_box_within_bounds() {
    assert!(UiGradientImage::new(quarter_fill(0.0), [0.0, 40.0]).is_none());
    assert!(UiGradientImage::new(quarter_fill(0.0), [f32::NAN, 40.0]).is_none());
    let image = UiGradientImage::new(quarter_fill(0.0), [10.5, 100_000.0]).expect("pixels");
    assert_eq!(image.size(), [11, UiGradientImage::MAX_DIMENSION]);
}
