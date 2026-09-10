use super::ScriptCtx;
use crate::behavior::{BehaviorHandle, Behaviors};

impl ScriptCtx<'_> {
    /// Begin this script instance's explicit behavior. Reset its typed state
    /// before restarting; concurrent executions require separate instances.
    pub fn start_behavior(&mut self) -> BehaviorHandle {
        let owner = self
            .self_cid
            .or(self.behavior_owner)
            .expect("start_behavior requires a script instance");
        self.get::<Behaviors>()
            .expect("script attachment carries behavior scheduling")
            .start(owner)
    }
}
