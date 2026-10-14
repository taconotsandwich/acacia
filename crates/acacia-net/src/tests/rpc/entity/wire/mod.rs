use super::*;

#[test]
fn full_width_identity_and_sequence_round_trip() {
    let call = ScriptRpcCall::new(
        NetworkEntityId::new(u64::MAX).unwrap(),
        u64::MAX - 1,
        u64::MAX,
        u32::MAX,
        vec![1, 2, 3],
    )
    .unwrap();
    assert_eq!(ScriptRpcCall::decode(&call.encode()).unwrap(), call);
}

#[test]
fn reject_unbounded_truncated_and_noncanonical_calls() {
    let call = ScriptRpcCall::new(NetworkEntityId::new(1).unwrap(), 2, 3, 4, vec![5]).unwrap();
    let bytes = call.encode();
    for end in 0..bytes.len() {
        assert!(ScriptRpcCall::decode(&bytes[..end]).is_err());
    }
    for offset in [0, 8, 16] {
        let mut invalid = bytes.clone();
        invalid[offset..offset + 8].fill(0);
        assert_eq!(
            ScriptRpcCall::decode(&invalid),
            Err(ScriptRpcWireError::ZeroIdentity)
        );
    }
    let mut invalid = bytes.clone();
    invalid.extend_from_slice(&[6]);
    assert_eq!(
        ScriptRpcCall::decode(&invalid),
        Err(ScriptRpcWireError::Length)
    );
    invalid = bytes;
    invalid[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        ScriptRpcCall::decode(&invalid),
        Err(ScriptRpcWireError::PayloadLimit)
    );
}
