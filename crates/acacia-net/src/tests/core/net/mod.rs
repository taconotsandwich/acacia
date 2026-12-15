use super::*;
use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

#[test]
fn maximum_application_payload_produces_deliverable_transport_frame() {
    let payload = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES];
    let frame = encode_raw_frame(
        MessageTypeId::from_raw_unchecked(1),
        ChannelKind::ReliableOrdered,
        &payload,
    )
    .expect("the application payload ceiling must be accepted");

    assert_eq!(frame.len(), MAX_TRANSPORT_FRAME_BYTES);

    let oversized = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
    assert!(matches!(
        encode_raw_frame(
            MessageTypeId::from_raw_unchecked(1),
            ChannelKind::ReliableOrdered,
            &oversized
        ),
        Err(NetError::FrameTooLarge(size))
            if size == MAX_TRANSPORT_FRAME_BYTES + 1
    ));
}

#[test]
fn session_generation_advances_monotonically_and_skips_zero_on_wrap() {
    let initial = SessionGeneration::INITIAL;
    assert_eq!(initial.value(), 0);
    assert_eq!(initial, SessionGeneration::default());
    assert_eq!(initial.next().value(), 1);
    assert_eq!(initial.next().next().value(), 2);
    assert_eq!(SessionGeneration(u64::MAX).next().value(), 1);
}
