/// The slider's normalized `(min, max)` range. A `max` below `min` collapses to
/// a zero-width range at `min`, replicating the runtime `slider_range`.
pub fn normalize(min: f32, max: f32) -> (f32, f32) {
    if max < min {
        (min, min)
    } else {
        (min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_range_passes_through() {
        assert_eq!(normalize(0.0, 1.0), (0.0, 1.0));
        assert_eq!(normalize(2.0, 5.0), (2.0, 5.0));
        assert_eq!(normalize(-4.0, 4.0), (-4.0, 4.0));
    }

    #[test]
    fn equal_bounds_are_not_collapsed_further() {
        assert_eq!(normalize(3.0, 3.0), (3.0, 3.0));
    }

    #[test]
    fn inverted_range_collapses_to_min() {
        assert_eq!(normalize(5.0, 2.0), (5.0, 5.0));
        assert_eq!(normalize(-1.0, -3.0), (-1.0, -1.0));
        assert_eq!(normalize(0.0, -0.0001), (0.0, 0.0));
    }
}
