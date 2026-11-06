use acacia_rhi::{QuerySetHandle, SubmissionId, TimestampReadback};

use super::{SamplingMode, decode_results, select_mode, validate_sample_submissions};

mod native;

#[test]
fn partial_command_sampling_does_not_advertise_a_complete_timestamp_path() {
    assert_eq!(select_mode(false, false, false, false), None);
    assert_eq!(select_mode(false, true, true, false), None);
    assert_eq!(select_mode(false, false, true, true), None);
    assert_eq!(select_mode(false, true, false, true), None);
    assert_eq!(
        select_mode(false, true, true, true),
        Some(SamplingMode::Command)
    );
    assert_eq!(
        select_mode(true, false, false, false),
        Some(SamplingMode::Stage)
    );
}

#[test]
fn resolved_timestamp_bytes_keep_their_raw_values() {
    let values = [123_456_789_u64, 987_654_321_u64];
    let bytes: Vec<u8> = values.into_iter().flat_map(u64::to_ne_bytes).collect();
    assert_eq!(decode_results(&bytes, 2).unwrap(), values);
    assert!(decode_results(&bytes[..15], 2).is_err());
    assert!(decode_results(&bytes, 1).is_err());
    assert!(decode_results(&0_u64.to_ne_bytes(), 1).is_err());
    assert!(decode_results(&u64::MAX.to_ne_bytes(), 1).is_err());
}

#[test]
fn readback_rejects_unwritten_and_later_reused_slots() {
    let first = SubmissionId::new(1).unwrap();
    let later = SubmissionId::new(2).unwrap();
    let request = TimestampReadback {
        query_set: QuerySetHandle::from_parts(0, 1).unwrap(),
        range: 0..2,
        after: first,
    };
    assert!(validate_sample_submissions(&[Some(first), Some(first)], &request).is_ok());
    assert!(validate_sample_submissions(&[Some(first), None], &request).is_err());
    assert!(validate_sample_submissions(&[Some(first), Some(later)], &request).is_err());
    assert!(validate_sample_submissions(&[], &request).is_err());
}
