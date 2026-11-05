use super::super::*;
use super::support::{CAPTURE, world};

#[test]
fn methods_preserve_attachment_identity_and_canonical_payload_boundaries() {
    for length in [0, 3, 8, 65_536] {
        let mut world = world();
        let payload = vec![0xab; length];
        assert!(dispatch_controls(
            &mut world,
            &[DispatchControlBatch::Method {
                target: DispatchMethodTarget {
                    gc_handle: u64::MAX,
                    entity_bits: 2,
                    script_type_id: 3,
                    attachment_identity: 4,
                    method_id: u64::MAX - 1,
                },
                payload: payload.clone(),
            }]
        ));
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            let (entry, arguments) = &capture.methods[0];
            assert_eq!(entry.gc_handle, u64::MAX);
            assert_eq!(entry.attachment_identity, 4);
            assert_eq!(entry.method_id, u64::MAX - 1);
            assert_eq!(arguments, &payload);
            assert_eq!(entry.arguments_length as usize, length);
            assert_eq!(entry.arguments_offset, if length == 0 { 0 } else { 144 });
            assert_eq!(capture.headers[0].used_bytes as usize, 144 + align8(length));
        });
    }
}
