use acacia_input::{ControlId, InputResource};

pub(super) fn control_id_for(input: &InputResource, path: &str) -> Option<ControlId> {
    input.interner.lookup(path).map(ControlId)
}
