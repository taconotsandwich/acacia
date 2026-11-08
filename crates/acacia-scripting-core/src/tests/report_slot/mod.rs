use super::*;

#[test]
fn a_message_is_trimmed_and_taken_once() {
    let slot = ReportSlot::new("test report");
    slot.record(Ok(b"  boom: it failed\n".as_slice()));
    assert_eq!(slot.take().as_deref(), Some("boom: it failed"));
    assert_eq!(slot.take(), None, "a message is taken once");
}

#[test]
fn a_blank_or_empty_message_clears_the_earlier_one() {
    let slot = ReportSlot::new("test report");
    for blank in [b"   ".as_slice(), b"".as_slice()] {
        slot.record(Ok(b"earlier".as_slice()));
        slot.record(Ok(blank));
        assert_eq!(slot.take(), None);
    }
}

#[test]
fn a_later_message_replaces_the_earlier_one() {
    let slot = ReportSlot::new("test report");
    slot.record(Ok(b"first".as_slice()));
    slot.record(Ok(b"second".as_slice()));
    assert_eq!(slot.take().as_deref(), Some("second"));
}

#[test]
fn invalid_utf8_is_kept_lossily() {
    let slot = ReportSlot::new("test report");
    slot.record(Ok([b'o', 0xff, b'k'].as_slice()));
    assert_eq!(slot.take().as_deref(), Some("o\u{fffd}k"));
}

#[test]
fn an_unreadable_message_is_reported_by_what_the_slot_reports() {
    let slot = ReportSlot::new("test report");
    slot.record(Err(ArgError::Null { len: Some(4) }));
    assert_eq!(
        slot.take().as_deref(),
        Some("the test report could not be read: null pointer with length 4")
    );
}
