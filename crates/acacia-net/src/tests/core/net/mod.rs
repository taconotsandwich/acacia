use super::*;
use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

#[test]
fn maximum_application_payload_produces_deliverable_transport_frame() {
    let payload = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES];
    let frame = encode_raw_frame(MessageTypeId(1), ChannelKind::ReliableOrdered, &payload)
        .expect("the application payload ceiling must be accepted");

    assert_eq!(frame.len(), MAX_TRANSPORT_FRAME_BYTES);

    let oversized = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
    assert!(matches!(
        encode_raw_frame(
            MessageTypeId(1),
            ChannelKind::ReliableOrdered,
            &oversized
        ),
        Err(NetError::FrameTooLarge(size))
            if size == MAX_TRANSPORT_FRAME_BYTES + 1
    ));
}
