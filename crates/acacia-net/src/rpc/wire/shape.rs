//! The layout a [`NetWire`](super::NetWire) type names, and the RPC
//! signature text C# writes for it.
//!
//! A struct's shape lives in one static per struct and names each field's
//! shape by the function that builds it, so structs that hold each other
//! point at each other instead of containing each other. The signature walk
//! keeps a stack of the structs it is inside and names a repeat `back<N>`,
//! `N` counting the structs between the repeat and the one it repeats,
//! exactly as C# does, so it stops at the first repeat.

use std::fmt::Write as _;
use std::sync::OnceLock;

/// How a type goes in an RPC signature.
#[derive(Clone, Copy)]
pub enum WireShape {
    /// Fixed text: a primitive, an enum, an engine type.
    Text(&'static str),
    /// A sequence of the element: `seq<element>`.
    Seq(fn() -> WireShape),
    /// An optional element: `option<element>`.
    Option(fn() -> WireShape),
    /// A struct: `struct<Name:type,...>`, or `back<N>` inside itself.
    Struct(&'static WireStruct),
}

/// A struct field's C# name and the function that builds its shape.
pub type WireField = (&'static str, fn() -> WireShape);

/// A struct's shape, held in a static.
pub struct WireStruct {
    /// The Rust path that tells this struct from every other.
    path: &'static str,
    /// Each field, in declaration order.
    fields: &'static [WireField],
    reaches_itself: OnceLock<bool>,
}

impl WireStruct {
    /// The struct at `path` with these fields.
    pub const fn new(path: &'static str, fields: &'static [WireField]) -> Self {
        Self {
            path,
            fields,
            reaches_itself: OnceLock::new(),
        }
    }

    /// The Rust path that tells this struct from every other.
    pub fn path(&self) -> &'static str {
        self.path
    }

    /// Whether the struct holds itself, directly or through other structs,
    /// so its codec counts levels as C# does. Found on first use.
    pub fn reaches_itself(&'static self) -> bool {
        *self
            .reaches_itself
            .get_or_init(|| write(WireShape::Struct(self), &mut Vec::new(), &mut String::new()))
    }
}

const RPC_PREFIX: &str = "acacia.rpc:";

/// The RPC signature id of arguments with these shapes: the hash C#
/// computes over the same text.
pub fn rpc_signature_id(arguments: &[WireShape]) -> u64 {
    xxhash_rust::const_xxh3::xxh3_64(rpc_signature_text(arguments).as_bytes())
}

/// The RPC signature text of arguments with these shapes.
pub fn rpc_signature_text(arguments: &[WireShape]) -> String {
    let mut text = String::from(RPC_PREFIX);
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        // Each argument starts outside every struct, as in C#.
        write(*argument, &mut Vec::new(), &mut text);
    }
    text
}

/// Writes `shape` inside the structs `open`, outermost first. Returns
/// whether a repeat names the outermost open struct.
fn write(shape: WireShape, open: &mut Vec<&'static str>, out: &mut String) -> bool {
    match shape {
        WireShape::Text(text) => {
            out.push_str(text);
            false
        }
        WireShape::Seq(element) => wrap("seq", element(), open, out),
        WireShape::Option(element) => wrap("option", element(), open, out),
        WireShape::Struct(shape) => {
            if let Some(hops) = open.iter().rev().position(|path| *path == shape.path) {
                write!(out, "back<{hops}>").unwrap();
                return hops + 1 == open.len();
            }
            open.push(shape.path);
            out.push_str("struct<");
            let mut reaches = false;
            for (index, (name, field)) in shape.fields.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(name);
                out.push(':');
                reaches |= write(field(), open, out);
            }
            out.push('>');
            open.pop();
            reaches
        }
    }
}

fn wrap(kind: &str, element: WireShape, open: &mut Vec<&'static str>, out: &mut String) -> bool {
    out.push_str(kind);
    out.push('<');
    let reaches = write(element, open, out);
    out.push('>');
    reaches
}

#[cfg(test)]
#[path = "../../tests/rpc/wire/shape.rs"]
mod tests;
