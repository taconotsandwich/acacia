use acacia_input::ControlId;
use acacia_input::engine::InputState;

pub(super) fn control_id_for(input: &InputState, path: &str) -> Option<ControlId> {
    input.interner.lookup(path).map(ControlId)
}
