use super::*;

/// One test owns the process-wide slot, so the steps run in order.
#[test]
fn the_export_reports_into_the_bootstrap_slot() {
    take();
    let message = "  boom: the bootstrap failed\n";
    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe { acacia_managed_report_bootstrap_error(message.as_ptr(), message.len() as i32) };
    assert_eq!(take().as_deref(), Some("boom: the bootstrap failed"));
    assert_eq!(take(), None, "a message is taken once");

    // SAFETY: a null pointer with a length is rejected before any read.
    unsafe { acacia_managed_report_bootstrap_error(std::ptr::null(), 4) };
    assert_eq!(
        take().as_deref(),
        Some("the managed bootstrap error could not be read: null pointer with length 4")
    );
}
