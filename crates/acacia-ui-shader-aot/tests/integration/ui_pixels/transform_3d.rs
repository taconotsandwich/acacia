//! A box turned out of the plane is drawn as its projected quad, with its
//! picture sampled perspective-correct across it.

use super::{SIZE, assert_pixel, gallery};

const BLUE: [u8; 4] = [0, 0, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// A 32 px card at the canvas centre, blue on its left half and red on its
/// right, turned 60 degrees about its vertical centre line in front of an eye
/// 64 px away that looks at the same centre.
///
/// The turn brings the left edge 13.9 px nearer the eye, which draws it at
/// x = 21.8 from y = 11.6 to 52.4, and takes the right edge as far away, which
/// draws it at x = 38.6.
#[test]
fn a_tilted_card_is_foreshortened_and_its_picture_follows_the_tilt() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } #container { perspective: 64px; } \
        #card { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
        object-fit: fill; image-rendering: pixelated; transform: rotateY(60deg); }";
    let mut world = gallery::authored(css, r#"<img id="card" src="halves.png">"#, false, SIZE);
    let pixels = gallery::draw(&gpu, &mut world);

    // The middle of the picture is drawn at the canvas centre, x = 32. A
    // picture stretched evenly across the drawn quad would put it at 30.2,
    // half way between the edges, and draw these two red.
    assert_pixel(&pixels, [30, 32], BLUE, 2);
    assert_pixel(&pixels, [31, 32], BLUE, 2);
    assert_pixel(&pixels, [34, 32], RED, 2);
    // The near edge reaches above and below the box it was laid out as.
    assert_pixel(&pixels, [23, 13], BLUE, 2);
    assert_pixel(&pixels, [23, 50], BLUE, 2);
    // The far edge falls short of it.
    assert_pixel(&pixels, [44, 32], BLACK, 1);
    assert_pixel(&pixels, [36, 16], BLACK, 1);
}

#[test]
fn perspective_origin_moves_the_eye_over_a_tilted_card() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let centered_css = "#image { display: none; } #container { perspective: 64px; } \
        #card { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
        object-fit: fill; image-rendering: pixelated; transform: rotateY(60deg); }";
    let mut centered_world = gallery::authored(centered_css, r#"<img id="card" src="halves.png">"#, false, SIZE);
    let centered = gallery::draw(&gpu, &mut centered_world);
    assert_pixel(&centered, [18, 32], BLACK, 1);

    // Moving perspective-origin to the right edge (x = 64) shifts the near left edge
    // outward to the left across the centre of the left band.
    let shifted_css = "#image { display: none; } \
        #container { perspective: 64px; perspective-origin: right 50%; } \
        #card { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
        object-fit: fill; image-rendering: pixelated; transform: rotateY(60deg); }";
    let mut shifted_world = gallery::authored(shifted_css, r#"<img id="card" src="halves.png">"#, false, SIZE);
    let shifted = gallery::draw(&gpu, &mut shifted_world);
    assert_pixel(&shifted, [18, 32], BLUE, 2);
}
