use std::cell::RefCell;

use super::finish_import_reads;

#[test]
fn finish_import_reads_returns_first_error_when_present() {
    assert_eq!(finish_import_reads(RefCell::new(None)), Ok(()));
    let error = finish_import_reads(RefCell::new(Some("boom".to_string()))).unwrap_err();
    assert!(error.contains("boom"), "unexpected error: {error}");
}
