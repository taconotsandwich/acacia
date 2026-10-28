// Fitted half-float values, stored as ordinary generated Rust constants.
include!("ltc/block_0.rs");
include!("ltc/block_1.rs");
include!("ltc/block_2.rs");
include!("ltc/block_3.rs");

pub(super) const CHANNELS: [&[u16; 8192]; 4] = [&BLOCK_0, &BLOCK_1, &BLOCK_2, &BLOCK_3];
