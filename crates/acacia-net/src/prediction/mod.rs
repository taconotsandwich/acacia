//! Input history of client-side prediction.
//!
//! - [`seq`]: [`InputSeq`], the number of an input, compared with wraparound.
//! - [`buffer`]: [`InputBuffer`], the inputs a client has applied and the
//!   server has not confirmed.
//!
//! `rpc::prediction` runs the predicted RPCs of scripts on them: it applies an
//! input at once, drops the inputs that a snapshot confirms, and replays the
//! rest on top of the state in that snapshot.

pub mod buffer;
pub mod seq;

pub use buffer::{InputBuffer, InputFrame};
pub use seq::InputSeq;
