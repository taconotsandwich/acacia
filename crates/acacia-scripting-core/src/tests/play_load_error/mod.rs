use super::*;

/// One test owns the process-wide slot, so the steps run in order.
#[test]
fn the_export_reports_into_the_play_load_slot() {
    take();
    let message = "  System.IO.FileNotFoundException: Moment.Gameplay\n";
    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe { acacia_managed_report_play_load_error(message.as_ptr(), message.len() as i32) };
    // SAFETY: null with length 0 is the empty buffer a starting load reports.
    unsafe { acacia_managed_report_play_load_error(std::ptr::null(), 0) };
    assert_eq!(
        take(),
        None,
        "a load that starts clears the earlier message"
    );

    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe { acacia_managed_report_play_load_error(message.as_ptr(), message.len() as i32) };
    assert_eq!(
        take().as_deref(),
        Some("System.IO.FileNotFoundException: Moment.Gameplay")
    );
    assert_eq!(take(), None, "a message is taken once");

    // SAFETY: a null pointer with a length is rejected before any read.
    unsafe { acacia_managed_report_play_load_error(std::ptr::null(), 4) };
    assert_eq!(
        take().as_deref(),
        Some("the managed play load error could not be read: null pointer with length 4")
    );
}
