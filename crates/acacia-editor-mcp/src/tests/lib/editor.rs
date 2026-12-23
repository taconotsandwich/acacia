//! A host that passes every call on to one editor.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use acacia_editor_client::EditorClient;
use acacia_editor_protocol::{EditorHostResponse, routes::api};

use crate::{HostError, ToolCall, ToolHost};

struct Editor(EditorClient);

impl ToolHost for Editor {
    fn answer(
        &self,
        call: ToolCall,
    ) -> Pin<Box<dyn Future<Output = Result<EditorHostResponse, HostError>> + Send + '_>> {
        let mut client = self.0.fork();
        Box::pin(async move {
            let (verb, arguments) = match &call {
                ToolCall::List(arguments) => (api::AGENTIC_LIST, serde_json::to_value(arguments)?),
                ToolCall::Run(arguments) => (api::AGENTIC_RUN, serde_json::to_value(arguments)?),
                ToolCall::Observe(arguments) => (api::AGENTIC_OBSERVE, serde_json::to_value(arguments)?),
            };
            Ok(client.invoke(verb, arguments).await?)
        })
    }
}

/// The host in front of the editor on `socket`.
pub fn on(socket: &Path) -> Arc<dyn ToolHost> {
    Arc::new(Editor(EditorClient::new(socket.to_owned())))
}

/// A host whose editor is not there.
pub fn missing() -> Arc<dyn ToolHost> {
    on(Path::new("/unused.sock"))
}
