use std::sync::{Arc, Mutex};

use super::{MAX_SCRIPT_RPC_PAYLOAD_BYTES, ScriptRpcError};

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
#[path = "../tests/rpc/budget/mod.rs"]
mod tests;
