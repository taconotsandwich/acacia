//! Who answers the tool calls this server takes.

use std::error::Error;
use std::future::Future;
use std::pin::Pin;

use acacia_editor_protocol::EditorHostResponse;

use crate::tools::ToolCall;

/// Answers the calls of every client of one server.
///
/// Calls run side by side, all on one thread, so an answer that takes time awaits
/// it instead of holding the thread. An answer is dropped when its client
/// cancels the call or the call times out; work that must outlive that belongs
/// to the host, not to the answer.
pub trait ToolHost: Send + Sync {
    /// What the route of `call` replied, a refusal or a failure among it, or why
    /// there is no reply at all.
    fn answer(
        &self,
        call: ToolCall,
    ) -> Pin<Box<dyn Future<Output = Result<EditorHostResponse, HostError>> + Send + '_>>;
}

/// Why a host could not get a reply.
pub type HostError = Box<dyn Error + Send + Sync>;
