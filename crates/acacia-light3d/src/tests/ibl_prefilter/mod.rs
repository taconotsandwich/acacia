
use super::*;

#[test]
fn prefilter_size_constants() {
    assert_eq!(PREFILTER_BASE_SIZE, 128);
    assert_eq!(PREFILTER_MIP_COUNT, 6);
    assert_eq!(PREFILTER_BASE_SIZE >> (PREFILTER_MIP_COUNT - 1), 4);
}
