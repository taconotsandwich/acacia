use super::{ConnectionId, NetworkSession, SessionRole};

impl NetworkSession {
    pub(crate) fn record_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.connections.contains(&conn) {
            st.connections.push(conn);
        }
        // W9 C-B3: clear matching pending_dials entry (find by conn id).
        st.pending_dials.retain(|_, c| *c != conn);
    }

    pub(crate) fn forget_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.connections.retain(|c| *c != conn);
        // W9 C-B3: clear matching pending_dials entry too.
        st.pending_dials.retain(|_, c| *c != conn);
    }

    /// True while the world owns an authoritative server or host session.
    /// The FFI's `local_client_id` uses this to return its server sentinel.
    pub fn is_server(&self) -> bool {
        matches!(self.status().role, SessionRole::Server | SessionRole::Host)
    }

    /// W9 C-B3: clear the pending-dial entry for `conn`. Called by the
    /// `cancel_connect` path so a subsequent `connect(same_addr)` issues a
    /// fresh dial rather than returning the cancelled id.
    pub(crate) fn clear_pending_dial_for(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending_dials.retain(|_, c| *c != conn);
    }

    /// W10 M6 test affordance. Deliberately poisons the internal state
    /// `Mutex` by panicking inside a held lock guard. Used by the
    /// `runtime_survives_panic_in_lock_holder` regression test to prove
    /// every `state.lock()` call is poison-tolerant
    /// (`unwrap_or_else(|e| e.into_inner())`) and `NetworkSession` remains usable
    /// after a panic in any lock holder.
    ///
    /// Not part of the stable surface. Hidden from rustdoc.
    #[doc(hidden)]
    pub fn __w10_poison_state_for_test(&self) {
        let state = self.state.clone();
        // Spawn a thread that panics while holding the lock; the panic
        // unwinds and the `Mutex` transitions to the poisoned state.
        let _ = std::thread::spawn(move || {
            let _guard = state.lock().expect("first lock must succeed");
            panic!("W10 M6 test: deliberate panic inside state lock");
        })
        .join();
    }
}
