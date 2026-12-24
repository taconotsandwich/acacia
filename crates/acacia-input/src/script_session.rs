//! The script sessions that own input state.
//!
//! A script session tags what its scripts open in the input state: the
//! contexts they push, their text sessions and their fixed-step readers. A
//! C# session tags them with its generation, and Rust scripts with
//! [`RUST_SCRIPT_SESSION`]. Ending a session ends every one of them, so no
//! script's claim outlives the scripts that made it.

use crate::engine::InputState;

/// The script session tag of Rust scripts. C# script sessions count up from
/// 1, so no C# session shares it.
pub const RUST_SCRIPT_SESSION: u64 = 0;

impl InputState {
    /// End the script session `session`: pop the contexts it pushed for every
    /// user, release its fixed-step readers and end its text sessions.
    pub fn end_script_session(&mut self, session: u64) {
        #[cfg(feature = "action-maps")]
        {
            self.pop_session_contexts(session);
            self.fixed_readers.release_session(session);
        }
        self.end_text_sessions(session);
    }

    /// Pop every context the script session `session` pushed, for every user.
    #[cfg(feature = "action-maps")]
    pub fn pop_session_contexts(&mut self, session: u64) {
        let users = self.users().collect::<Vec<_>>();
        for user in users {
            if let Ok(state) = self.user_mut(user) {
                state.context_stack.pop_session(session);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/script_session.rs"]
mod tests;
