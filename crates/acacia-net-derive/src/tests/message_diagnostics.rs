//! Generic envelopes supply a type id that includes their payload type.
//!
//! ```compile_fail
//! #[derive(acacia_net_derive::NetMessage)]
//! struct Input<T>(T);
//! ```
//!
//! ```compile_fail
//! #[derive(acacia_net_derive::ServerRpc)]
//! struct Request<T> { input: T }
//! ```
//!
//! ```compile_fail
//! #[derive(acacia_net_derive::ClientRpc)]
//! struct Reply<T> { output: T }
//! ```
