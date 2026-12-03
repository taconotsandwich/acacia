use super::*;

#[test]
fn working_bytes_hold_the_samples_twice_and_one_staging_chunk() {
    // 1000 stereo frames: 2000 four-byte samples, once growing and once in
    // the final shared allocation, plus one stereo decode chunk.
    assert_eq!(working_bytes(1_000, 2).unwrap(), 2 * 2_000 * 4 + 4_096 * 2 * 4);
    assert_eq!(working_bytes(0, 1).unwrap(), 4_096 * 4);
    assert!(working_bytes(u64::MAX, 2).is_err());
}
