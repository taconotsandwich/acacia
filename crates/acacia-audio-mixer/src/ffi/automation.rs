use acacia_audio_clock::{AutomationHandle, ClockAutomationTarget};
pub fn handle(id: u64, target: ClockAutomationTarget) -> AutomationHandle {
    AutomationHandle::from_parts(id, target)
}
pub fn id(handle: AutomationHandle) -> u64 {
    handle.id()
}
