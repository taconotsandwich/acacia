use crate::{AutomationHandle, ClockAutomationTarget};
pub fn handle(id: u64, target: ClockAutomationTarget) -> AutomationHandle {
    AutomationHandle { id, target }
}
pub fn id(handle: AutomationHandle) -> u64 {
    handle.id
}
