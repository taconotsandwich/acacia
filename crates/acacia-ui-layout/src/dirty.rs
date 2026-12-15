use acacia_ui_style::UIDamage;
bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DirtyFlags: u8 {
        const STYLE_DIRTY = 0x01;
        const LAYOUT_DIRTY = 0x02;
        const PAINT_DIRTY = 0x04;
        /// The semantic tree must be derived again: what this node means to a
        /// platform accessibility client may have changed.
        const SEMANTICS_DIRTY = 0x08;
    }
}

impl From<UIDamage> for DirtyFlags {
    /// What a style change costs, as the flags the frame loop drains.
    ///
    /// Compositing is not a dirty flag: a composited change is handed to the
    /// compositor by the transition runtime, and a change outside a transition
    /// costs the repaint the damage already states.
    fn from(damage: UIDamage) -> Self {
        let mut flags = Self::empty();
        if damage.contains(UIDamage::LAYOUT) {
            flags |= Self::LAYOUT_DIRTY;
        }
        if damage.contains(UIDamage::PAINT) {
            flags |= Self::PAINT_DIRTY;
        }
        flags
    }
}
