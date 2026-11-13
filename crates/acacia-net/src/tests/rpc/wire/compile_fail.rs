//! Layouts C# cannot name fail to compile.
//!
//! A struct that holds itself other than through a `Vec` or `Option`:
//!
//! ```compile_fail,E0080
//! #[derive(acacia_net::rpc::wire::NetWire)]
//! struct Loop {
//!     inner: Box<Loop>,
//! }
//! ```
//!
//! More different structs nested in one another than `MAX_STRUCT_NESTING`:
//!
//! ```compile_fail,E0080
//! macro_rules! nested {
//!     ($last:ident) => {
//!         #[derive(acacia_net::rpc::wire::NetWire)]
//!         struct $last {
//!             value: acacia_net::rpc::wire::Color,
//!         }
//!     };
//!     ($outer:ident $inner:ident $($rest:ident)*) => {
//!         #[derive(acacia_net::rpc::wire::NetWire)]
//!         struct $outer {
//!             inner: $inner,
//!         }
//!         nested!($inner $($rest)*);
//!     };
//! }
//! nested!(
//!     N01 N02 N03 N04 N05 N06 N07 N08 N09 N10 N11 N12 N13 N14 N15 N16 N17
//!     N18 N19 N20 N21 N22 N23 N24 N25 N26 N27 N28 N29 N30 N31 N32 N33
//! );
//! ```
//!
//! A `Vec` directly inside a `Vec`, which C# cannot send either:
//!
//! ```compile_fail,E0080
//! #[derive(acacia_net::rpc::wire::NetWire)]
//! struct Grid {
//!     cells: Vec<Vec<u32>>,
//! }
//! ```
//!
//! A field whose type has no `NetWire` impl, whatever it is called:
//!
//! ```compile_fail,E0277
//! #[derive(serde::Serialize, serde::Deserialize)]
//! struct Vec2 {
//!     x: f32,
//! }
//!
//! #[derive(acacia_net::rpc::wire::NetWire)]
//! struct Plot {
//!     at: Vec2,
//! }
//! ```
