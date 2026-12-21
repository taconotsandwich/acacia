//! A struct with a hand-written codec derives its wire impls, and goes in a
//! `Vec` or an `Option` as C# lets it:
//!
//! ```rust
//! use acacia_net::NetError;
//! use acacia_net::core::net_serializable::{NetReader, NetSerializable, NetWriter};
//! use acacia_net::core::wire::{NetWire, RpcWire, rpc_signature_text};
//!
//! #[derive(Default, NetSerializable)]
//! #[net_serializable(name = "Game.Packed")]
//! struct Packed {
//!     level: u8,
//! }
//!
//! impl NetSerializable for Packed {
//!     fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
//!         w.write_u8(self.level);
//!         Ok(())
//!     }
//!
//!     fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetError> {
//!         self.level = r.read_u8()?;
//!         Ok(())
//!     }
//! }
//!
//! #[derive(NetWire)]
//! struct Party {
//!     leader: Option<Packed>,
//!     members: Vec<Packed>,
//! }
//!
//! assert_eq!(
//!     rpc_signature_text(&[Party::shape()]),
//!     "acacia.rpc:struct<Leader:option<netserializable<Game.Packed>>,\
//!      Members:seq<netserializable<Game.Packed>>>",
//! );
//! ```
//!
//! The derive needs the hand-written impl it hands values to:
//!
//! ```compile_fail,E0277
//! #[derive(Default, acacia_net::core::net_serializable::NetSerializable)]
//! struct Packed {
//!     level: u8,
//! }
//! ```
//!
//! As in C#, a script field cannot be `#[replicated]` with such a type,
//! since replication copies the field's storage and never calls its codec:
//!
//! ```compile_fail,E0277
//! use acacia_net::NetError;
//! use acacia_net::core::net_serializable::{NetReader, NetSerializable, NetWriter};
//!
//! #[derive(Clone, Default, NetSerializable)]
//! #[net_serializable(name = "Game.Packed")]
//! struct Packed {
//!     level: u8,
//! }
//!
//! impl NetSerializable for Packed {
//!     fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
//!         w.write_u8(self.level);
//!         Ok(())
//!     }
//!
//!     fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetError> {
//!         self.level = r.read_u8()?;
//!         Ok(())
//!     }
//! }
//!
//! #[acacia_script_rs::script::script(network_contract = "Game.Holder")]
//! #[derive(Clone, Default)]
//! struct Holder {
//!     #[replicated]
//!     packed: Packed,
//! }
//! ```
