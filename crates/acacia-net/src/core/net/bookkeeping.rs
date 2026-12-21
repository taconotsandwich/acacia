use super::{ConnectionId, NetSession, SessionRole, SessionState};

impl NetSession {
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

    /// True while the world owns a client or listen-host session.
    pub fn is_client(&self) -> bool {
        matches!(self.status().role, SessionRole::Client | SessionRole::Host)
    }

    /// True while the world owns a listen-host session.
    pub fn is_host(&self) -> bool {
        self.status().role == SessionRole::Host
    }

    /// True while the session is tearing down its active transport.
    pub fn is_stopping(&self) -> bool {
        self.status().state == SessionState::Stopping
    }

    /// W9 C-B3: clear the pending-dial entry for `conn`. Called by the
    /// `cancel_connect` path so a subsequent `connect(same_addr)` issues a
    /// fresh dial rather than returning the cancelled id.
    pub(crate) fn clear_pending_dial_for(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending_dials.retain(|_, c| *c != conn);
    }

    #[cfg(test)]
    pub(crate) fn poison_state_for_test(&self) {
        let state = self.state.clone();
        let _ = std::thread::spawn(move || {
            let _guard = state.lock().expect("first lock must succeed");
            panic!("deliberate panic inside state lock");
        })
        .join();
    }
}
