use acacia_ecs::Resource;

use super::index::DispatchAttachmentKey;

#[derive(Default)]
pub(super) struct ScriptDispatchScratch {
    pub(super) transitions: Vec<(DispatchAttachmentKey, u64, u64, u64, u16, bool)>,
    pub(super) started: Vec<DispatchAttachmentKey>,
    /// Reused backing storage for the per-phase batch crossing.
    pub(super) phase_entries: Vec<acacia_scripting_core::script_packet::DispatchPhaseEntry>,
}

impl Resource for ScriptDispatchScratch {}
