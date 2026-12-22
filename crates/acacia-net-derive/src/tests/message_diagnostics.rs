//! Generic envelopes supply a type id that includes their payload type.
//!
//! ```compile_fail
//! #[derive(acacia_net_derive::NetMessage)]
//! struct Input<T>(T);
//! ```
//!
//! An RPC attribute outside a `#[network_methods]` impl is refused, on a function and on a method.
//!
//! ```compile_fail
//! #[acacia_net_derive::server_rpc]
//! fn call() {}
//! ```
//!
//! ```compile_fail
//! struct Actor;
//! impl Actor {
//!     #[acacia_net_derive::client_rpc(target = "all")]
//!     fn call(&mut self) {}
//! }
//! ```
