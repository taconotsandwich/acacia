use super::*;

#[test]
fn reservation_covers_deferred_and_outbound_calls_and_releases_on_drop() {
    let budget = RpcSendBudget::default();
    let mut held = (0..MAX_OUTBOUND_CALLS)
        .map(|_| budget.reserve(1, 0).unwrap())
        .collect::<Vec<_>>();
    assert!(matches!(
        budget.reserve(1, 0),
        Err(ScriptRpcError::Capacity)
    ));
    held.pop();
    assert!(budget.reserve(1, 0).is_ok());
    drop(held);
    let held = (0..63)
        .map(|_| budget.reserve(1, 65536).unwrap())
        .collect::<Vec<_>>();
    assert!(matches!(
        budget.reserve(1, 65536),
        Err(ScriptRpcError::Capacity)
    ));
    drop(held);
    assert!(budget.reserve(1, 65536).is_ok());
}

#[test]
fn stale_permit_cannot_release_the_new_generation_budget() {
    let budget = RpcSendBudget::default();
    let old = budget.reserve(1, 65536).unwrap();
    let held = (0..MAX_OUTBOUND_CALLS)
        .map(|_| budget.reserve(2, 0).unwrap())
        .collect::<Vec<_>>();
    drop(old);
    assert!(matches!(
        budget.reserve(2, 0),
        Err(ScriptRpcError::Capacity)
    ));
    assert!(matches!(
        budget.reserve(1, 0),
        Err(ScriptRpcError::PeerNotReady)
    ));
    drop(held);
    assert!(budget.reserve(2, 0).is_ok());
}
