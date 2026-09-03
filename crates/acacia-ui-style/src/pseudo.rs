//! The interaction states a selector reads off an element.
//!
//! These are the facts no tree walk can answer: what the pointer is over, what
//! it is holding down, and where keyboard focus sits. The runtime recomputes
//! them once a frame and stores them per node, so matching a `:hover` rule
//! costs one bit test rather than a question to the input system.

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PseudoState: u8 {
        const HOVER  = 0x01;
        const ACTIVE = 0x02;
        const FOCUS  = 0x04;
        /// Focus the element is meant to advertise: focus that arrived by
        /// keyboard or from the platform, and focus on a control that takes
        /// typed text whichever way it arrived.
        const FOCUS_VISIBLE = 0x08;
        /// Focus sitting on this element or anywhere inside it.
        const FOCUS_WITHIN = 0x10;
    }
}
