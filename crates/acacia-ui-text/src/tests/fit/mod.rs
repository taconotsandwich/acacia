use super::fitted_size;

/// A line `advance` pixels wide per pixel of size, and every size it was
/// shaped at.
fn search(min: f32, max: f32, box_width: f32, advance: f32) -> (f32, f32, Vec<f32>) {
    let mut tried = Vec::new();
    let (size, width) = fitted_size(
        min,
        max,
        |width: &f32| *width <= box_width,
        |size| {
            tried.push(size);
            size * advance
        },
    );
    (size, width, tried)
}

#[test]
fn the_largest_half_pixel_step_that_fits_is_chosen() {
    // 6px of line per pixel of size in a 100px box: 16.5px is 99px wide and
    // 17px is 102px, so 16.5px is the size.
    let (size, width, _) = search(8.0, 64.0, 100.0, 6.0);
    assert_eq!(size, 16.5);
    assert_eq!(width, 99.0);
}

#[test]
fn a_text_that_fits_at_the_largest_size_is_shaped_only_there() {
    let (size, width, tried) = search(8.0, 32.0, 1000.0, 6.0);
    assert_eq!((size, width), (32.0, 192.0));
    assert_eq!(tried, [32.0]);
}

#[test]
fn a_text_too_wide_at_the_smallest_size_stays_at_it() {
    let (size, width, tried) = search(8.0, 32.0, 10.0, 6.0);
    assert_eq!((size, width), (8.0, 48.0));
    assert_eq!(tried, [32.0, 8.0]);
}

/// The largest size need not be a half-pixel step from the smallest: the
/// step past the last one below it is the largest size itself.
#[test]
fn the_largest_size_is_a_step_even_off_the_half_pixel_grid() {
    let (size, _, _) = search(8.0, 8.3, 49.0, 6.0);
    assert_eq!(size, 8.0, "8.3px is 49.8px wide");
    let (size, _, _) = search(8.0, 8.3, 50.0, 6.0);
    assert_eq!(size, 8.3);
}

#[test]
fn the_search_bisects_rather_than_walking_every_step() {
    // 1000 half-pixel steps from 1px to 501px.
    let (size, _, tried) = search(1.0, 501.0, 1000.0, 3.0);
    assert_eq!(size, 333.0);
    assert!(tried.len() <= 13, "{} shapes: {tried:?}", tried.len());
}

#[test]
fn a_range_of_one_size_is_shaped_once() {
    let (size, _, tried) = search(12.0, 12.0, 10.0, 6.0);
    assert_eq!(size, 12.0);
    assert_eq!(tried, [12.0]);
}
