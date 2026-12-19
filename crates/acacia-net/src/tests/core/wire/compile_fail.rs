//! Layouts C# cannot name fail to compile.
//!
//! A `Box`, which no NetWire type holds, so a struct holds itself only
//! through a `Vec`, as every C# struct cycle passes through a list:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Loop {
//!     inner: Box<Loop>,
//! }
//! ```
//!
//! A `Box` inside an `Option` either, as C# holds a `Nullable` inline:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Chain {
//!     next: Option<Box<Chain>>,
//! }
//! ```
//!
//! A `Vec` directly inside a `Vec`, which C# cannot send either:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Grid {
//!     cells: Vec<Vec<u32>>,
//! }
//! ```
//!
//! An `Option` directly inside an `Option`, as C# has no `Nullable` of a
//! `Nullable`:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Maybe {
//!     value: Option<Option<u32>>,
//! }
//! ```
//!
//! An `Option` of a `Vec`, as C# has no `Nullable` of a list:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Roster {
//!     names: Option<Vec<u32>>,
//! }
//! ```
//!
//! An `Option` of a `String`, as a C# string carries no null on the wire:
//!
//! ```compile_fail,E0277
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Badge {
//!     label: Option<String>,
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
//! #[derive(acacia_net::core::wire::NetWire)]
//! struct Plot {
//!     at: Vec2,
//! }
//! ```
