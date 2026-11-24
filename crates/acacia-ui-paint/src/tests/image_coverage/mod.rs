//! An image's alpha kept for the hit test: read back texel by texel, cut down
//! for a large image, and kept only while some element wants it.

use super::*;

/// An RGBA8 image `width` texels wide whose alpha is `alpha`, row by row.
fn texture(width: u32, alpha: &[u8]) -> Texture {
    Texture {
        width,
        height: alpha.len() as u32 / width,
        format: ImageFormat::Rgba8,
        data: alpha.iter().flat_map(|&a| [255, 255, 255, a]).collect(),
        mips: Vec::new(),
    }
}

#[test]
fn a_mask_reads_back_each_texels_alpha() {
    let mask = UiCoverageMask::of(&texture(2, &[0, 255, 128, 51])).expect("an RGBA8 image");

    assert_eq!(mask.natural_size(), [2.0, 2.0]);
    assert_eq!(mask.factor(), 1);
    assert_eq!(
        [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]].map(|uv| mask.alpha_at(uv)),
        [0.0, 1.0, 128.0 / 255.0, 0.2]
    );
    assert_eq!(
        mask.alpha_at([1.0, 1.0]),
        0.2,
        "the far edge is the last texel"
    );
    for off in [[-0.01, 0.5], [0.5, 1.01], [f32::NAN, 0.5]] {
        assert_eq!(mask.alpha_at(off), 0.0, "off the image at {off:?}");
    }
}

#[test]
fn a_large_image_is_cut_down_without_losing_a_solid_texel() {
    let mut alpha = vec![0; 1030 * 2];
    alpha[1030 + 1001] = 255;
    let mask = UiCoverageMask::of(&texture(1030, &alpha)).expect("an RGBA8 image");

    assert_eq!(
        mask.factor(),
        3,
        "1030 texels fit 512 cells three to a cell"
    );
    assert_eq!(mask.alpha.len(), 344, "344 cells by one");
    assert_eq!(
        mask.natural_size(),
        [1030.0, 2.0],
        "fitting still reads the image's own size"
    );
    let at = |x: f32, y: f32| mask.alpha_at([x / 1030.0, y / 2.0]);
    assert_eq!(
        at(999.5, 0.5),
        1.0,
        "a texel beside the solid one shares its cell"
    );
    assert_eq!(at(1002.5, 1.5), 0.0, "the next cell holds nothing solid");
}

#[test]
fn texels_the_cpu_cannot_read_have_no_mask() {
    let mut compressed = texture(4, &[255; 16]);
    compressed.format = ImageFormat::Bc7;
    assert_eq!(UiCoverageMask::of(&compressed), None);

    let mut short = texture(2, &[255; 4]);
    short.data.truncate(12);
    assert_eq!(
        UiCoverageMask::of(&short),
        None,
        "data shorter than its extent"
    );
}

#[test]
fn only_a_wanted_image_is_masked_and_one_nobody_wants_is_dropped() {
    let image = texture(1, &[255]);
    let mut coverage = UiImageCoverage::default();

    coverage.record("unwanted.png", &image);
    assert!(
        coverage.masks().get("unwanted.png").is_none(),
        "nothing asked for it"
    );

    coverage.want("button.png");
    coverage.record("button.png", &image);
    let held = coverage.masks();
    assert!(held.get("button.png").is_some());

    coverage.begin_frame();
    coverage.retain_wanted();
    assert!(
        coverage.masks().get("button.png").is_none(),
        "no element wants it now"
    );
    assert!(
        held.get("button.png").is_some(),
        "a canvas still holding last frame's masks keeps them"
    );
}
