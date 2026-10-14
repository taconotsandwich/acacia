use std::sync::{Arc, Mutex};

use super::{ScriptRpcError, MAX_SCRIPT_RPC_PAYLOAD_BYTES};

pub(crate) const MAX_OUTBOUND_CALLS: usize = 1024;
const MAX_OUTBOUND_BYTES: usize = 4 * 1024 * 1024;
const WIRE_OVERHEAD: usize = 40;

#[derive(Default)]
struct State {
    generation: u64,
    calls: usize,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct RpcSendBudget(Arc<Mutex<State>>);

pub(crate) struct RpcSendPermit {
    budget: Arc<Mutex<State>>,
    generation: u64,
    bytes: usize,
}

impl RpcSendBudget {
    pub(crate) fn reserve(
        &self,
        generation: u64,
        payload_bytes: usize,
    ) -> Result<RpcSendPermit, ScriptRpcError> {
        if payload_bytes > MAX_SCRIPT_RPC_PAYLOAD_BYTES {
            return Err(ScriptRpcError::Capacity);
        }
        let bytes = payload_bytes + WIRE_OVERHEAD;
        let mut state = self.0.lock().unwrap();
        if generation < state.generation {
            return Err(ScriptRpcError::PeerNotReady);
        }
        if generation != state.generation {
            *state = State {
                generation,
                ..State::default()
            };
        }
        if state.calls >= MAX_OUTBOUND_CALLS || state.bytes + bytes > MAX_OUTBOUND_BYTES {
            return Err(ScriptRpcError::Capacity);
        }
        state.calls += 1;
        state.bytes += bytes;
        Ok(RpcSendPermit {
            budget: self.0.clone(),
            generation,
            bytes,
        })
    }
}

impl Drop for RpcSendPermit {
    fn drop(&mut self) {
        let mut state = self.budget.lock().unwrap();
        if state.generation == self.generation {
            state.calls -= 1;
            state.bytes -= self.bytes;
        }
    }
}

#[cfg(test)]
mod tests {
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
}
