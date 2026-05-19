bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PseudoState: u8 {
        const HOVER  = 0x01;
        const ACTIVE = 0x02;
        const FOCUS  = 0x04;
    }
}
