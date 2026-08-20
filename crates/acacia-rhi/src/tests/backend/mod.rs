use super::SubmissionId;

#[test]
fn submission_zero_is_reserved() {
    assert!(SubmissionId::new(0).is_none());
    assert_eq!(SubmissionId::new(7).map(SubmissionId::get), Some(7));
}
