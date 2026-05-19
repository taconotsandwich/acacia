bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DirtyFlags: u8 {
        const STYLE_DIRTY = 0x01;
        const LAYOUT_DIRTY = 0x02;
        const PAINT_DIRTY = 0x04;
    }
}
