use super::*;

#[test]
fn test_lod_query_rates() {
    let config = MotionMatchLodConfig::default();
    assert_eq!(effective_query_rate(&config, 0), Some(1));
    assert_eq!(effective_query_rate(&config, 1), Some(4));
}

#[test]
fn test_lod2_fallback() {
    let config = MotionMatchLodConfig::default();
    // With fallback enabled (default), LOD 2+ returns None.
    assert_eq!(effective_query_rate(&config, 2), None);
    assert_eq!(effective_query_rate(&config, 5), None);

    // With fallback disabled, LOD 2+ doubles the LOD 1 rate.
    let no_fallback = MotionMatchLodConfig {
        lod2_fallback: false,
        ..Default::default()
    };
    assert_eq!(effective_query_rate(&no_fallback, 2), Some(8));
    assert_eq!(effective_query_rate(&no_fallback, 3), Some(8));
}
