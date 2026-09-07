use super::*;

const RAMP_BYTES: usize = RAMP_WIDTH as usize * 4;

fn texel(ramps: &UiGradientRamps, row: u32, texel: usize) -> [u8; 4] {
    let start = row as usize * RAMP_BYTES + texel * 4;
    let bytes = &ramps.texels()[start..start + 4];
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

#[test]
fn one_stop_list_gets_one_row_however_its_colour_line_runs() {
    let stops = [unplaced(RED), unplaced(BLUE)];
    let across = NormalizedGradient::normalize(linear(), &stops).expect("normalizes");
    let outwards = NormalizedGradient::normalize(radial(), &stops).expect("normalizes");
    let mut ramps = UiGradientRamps::new();

    assert_eq!(ramps.row(&across), 0);
    assert_eq!(ramps.row(&outwards), 0);
    assert_eq!(ramps.len(), 1);
    assert_eq!(across.ramp_key(), outwards.ramp_key());
}

#[test]
fn different_colours_get_different_rows() {
    let first = normalize(&[unplaced(RED), unplaced(BLUE)]);
    let second = normalize(&[unplaced(BLACK), unplaced(WHITE)]);
    let mut ramps = UiGradientRamps::new();

    assert_eq!(ramps.row(&first), 0);
    assert_eq!(ramps.row(&second), 1);
    assert_eq!(ramps.row(&first), 0);
    assert_eq!(ramps.len(), 2);
    assert_ne!(first.ramp_key(), second.ramp_key());
}

#[test]
fn the_store_doubles_and_keeps_what_it_rasterized() {
    let mut ramps = UiGradientRamps::new();
    assert!(ramps.is_empty());

    let mut heights = Vec::new();
    for step in 0..5 {
        let shade = step as f32 / 8.0;
        ramps.row(&normalize(&[
            unplaced([shade, shade, shade, 1.0]),
            unplaced(WHITE),
        ]));
        heights.push(ramps.height());
    }

    assert_eq!(heights, vec![1, 2, 4, 4, 8]);
    assert_eq!(ramps.texels().len(), 8 * RAMP_BYTES);
    assert_eq!(ramps.len(), 5);
    // Row zero was rasterized when the store was one row tall and has survived
    // three regrowths since.
    assert_eq!(texel(&ramps, 0, 0), [6, 6, 6, 255]);
    assert_eq!(texel(&ramps, 4, 0), [188, 188, 188, 255]);
    // Rows nothing has claimed are transparent rather than stale.
    assert_eq!(texel(&ramps, 7, 0), [0, 0, 0, 0]);
}

#[test]
fn a_linear_ramp_is_encoded_for_srgb_texture_storage() {
    let mut ramps = UiGradientRamps::new();
    let row = ramps.row(&normalize(&[unplaced(BLACK), unplaced(WHITE)]));

    assert_eq!(texel(&ramps, row, 0), [6, 6, 6, 255]);
    assert_eq!(texel(&ramps, row, 255), [255, 255, 255, 255]);
    assert_eq!(texel(&ramps, row, 127), [187, 187, 187, 255]);
}

#[test]
fn a_hard_edge_falls_between_two_texels() {
    let mut ramps = UiGradientRamps::new();
    let row = ramps.row(&normalize(&[stop(RED, 0.5), stop(BLUE, 0.5)]));

    assert_eq!(texel(&ramps, row, 127), [255, 0, 0, 255]);
    assert_eq!(texel(&ramps, row, 128), [0, 0, 255, 255]);
}

#[test]
fn the_revision_moves_only_when_a_ramp_is_rasterized() {
    let gradient = normalize(&[unplaced(RED), unplaced(BLUE)]);
    let mut ramps = UiGradientRamps::new();
    assert_eq!(ramps.revision(), 0);

    ramps.row(&gradient);
    let after_first = ramps.revision();
    assert_ne!(after_first, 0);

    ramps.row(&gradient);
    assert_eq!(ramps.revision(), after_first);

    ramps.row(&normalize(&[unplaced(BLACK), unplaced(WHITE)]));
    assert_ne!(ramps.revision(), after_first);
}

#[test]
fn an_encoded_ramp_retains_dark_rgb_precision_and_linear_alpha() {
    let authored = [16.0 / 255.0, 18.0 / 255.0, 23.0 / 255.0, 0.5];
    let linear = crate::srgb_to_linear(authored);
    let mut ramps = UiGradientRamps::new();
    let row = ramps.row(&normalize(&[unplaced(linear), unplaced(linear)]));
    for sample in [0, 127, 255] {
        assert_eq!(texel(&ramps, row, sample), [16, 18, 23, 128]);
    }
}
