use crate::{
    BATCH_STATUS_CURSOR_OVERRUN, BATCH_STATUS_INSUFFICIENT_BUFFER, BATCH_STATUS_INVALID_CURSOR,
    DRAIN_FLAG_ADVANCE_CURSOR, DRAIN_FLAG_ALLOW_UI_PROXY,
};

/// The managed `EngineEventDispatcher` sends the drain flags and reads the
/// status bits as literals, so their values are part of the drain's ABI.
#[test]
fn drain_flags_and_batch_status_bits_keep_their_wire_values() {
    assert_eq!([DRAIN_FLAG_ADVANCE_CURSOR, DRAIN_FLAG_ALLOW_UI_PROXY], [1, 2]);
    assert_eq!(
        [
            BATCH_STATUS_INVALID_CURSOR,
            BATCH_STATUS_CURSOR_OVERRUN,
            BATCH_STATUS_INSUFFICIENT_BUFFER
        ],
        [1, 2, 4]
    );
}
