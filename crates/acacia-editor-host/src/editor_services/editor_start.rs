use acacia_editor::session::{EditorCommandResult, EditorRefreshHint};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use super::EditorServices;
use crate::live_routes::RequestOutcome;

impl EditorServices {
    /// `Launcher.Editor.Start`: have the launcher start the editor, and go on as
    /// the job that ends when it is ready.
    pub(crate) fn start_editor_route(&self, request: &EditorHostRequest) -> RequestOutcome {
        match self.background.start_editor(&mut self.session.borrow_mut(), request) {
            Ok(job) => {
                let start = EditorCommandResult::succeeded(
                    "The editor is starting.",
                    "launcher",
                    vec![EditorRefreshHint::Jobs],
                );
                RequestOutcome::began(start, Some(job))
            }
            Err(error) => EditorHostResponse::error(error.kind, error.message).into(),
        }
    }
}
