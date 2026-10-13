use super::*;

#[test]
fn update_reports_only_byte_changes() {
    let mut snapshot = UploadSnapshot::default();

    assert!(snapshot.update(&[]));
    assert!(!snapshot.update(&[]));
    assert!(snapshot.update(&[1, 2, 3]));
    assert!(!snapshot.update(&[1, 2, 3]));
    assert!(snapshot.update(&[1, 2, 4]));
}
