use super::{EditorCommandResult, EditorSession};
use crate::package::SessionEvent;

impl EditorSession {
    pub(super) fn notify_session_lifecycle(
        &mut self,
        event: SessionEvent<'_>,
    ) -> Option<EditorCommandResult> {
        let hooks = crate::package::session_lifecycle_hooks();
        let mut failure = None;
        for hook in hooks {
            if let Some(result) = (hook.event)(self, event) {
                failure.get_or_insert(result);
            }
        }
        failure
    }
}
