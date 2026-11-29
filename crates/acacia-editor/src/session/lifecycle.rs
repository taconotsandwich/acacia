use super::{EditorCommandResult, EditorSession};
use crate::package::{SESSION_LIFECYCLE_HOOKS, SessionEvent};

impl EditorSession {
    pub(super) fn notify_session_lifecycle(
        &mut self,
        event: SessionEvent<'_>,
    ) -> Option<EditorCommandResult> {
        let mut hooks: Vec<_> = SESSION_LIFECYCLE_HOOKS.iter().collect();
        hooks.sort_by_key(|hook| hook.package);
        let mut failure = None;
        for hook in hooks {
            if let Some(result) = (hook.event)(self, event) {
                failure.get_or_insert(result);
            }
        }
        failure
    }
}
