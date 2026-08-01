use super::*;

mod basic;
mod blend_spaces;
mod constraints;
mod montage;
mod motion_matching;
mod state_machine;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_node(&mut self, node: &GraphNode) {
        let handled = self.evaluate_basic(node)
            || self.evaluate_state_machine(node)
            || self.evaluate_montage(node)
            || self.evaluate_blend_spaces(node)
            || self.evaluate_constraints(node)
            || self.evaluate_motion_matching(node);
        debug_assert!(handled, "all graph node variants must be evaluated");
    }
}
