use super::*;

#[test]
fn host_delay_converts_ticks_and_saturates_past_or_extreme_timestamps() {
    let time = HostTime {
        numerator: 125,
        denominator: 3,
    };
    assert_eq!(time.between(12, 15), Duration::from_nanos(125));
    assert_eq!(time.between(15, 12), Duration::ZERO);
    assert_eq!(time.between(0, u64::MAX), Duration::from_nanos(u64::MAX));
}
