//! The layout a [`NetWire`](super::NetWire) type names, and the RPC
//! signature text C# writes for it.
//!
//! A struct's shape lives in one static per struct and names each field's
//! shape by the function that builds it, so structs that hold each other
//! point at each other instead of containing each other. The signature walk
//! keeps a stack of the structs it is inside and names a repeat `back<N>`,
//! `N` counting the structs between the repeat and the one it repeats,
//! exactly as C# does, so it stops at the first repeat.
//!
//! C# holds a `Nullable` inline, so a C# struct cycle must pass through a
//! list or array. A derived struct can reach itself only through a `Vec`,
//! but a hand-written shape is not bound by that, so the walk checks that a
//! `Vec` lies between each repeat and the struct it repeats, and panics
//! naming the struct when only `Option`s do: an RPC that sends it fails
//! when its script registers, and the struct fails as it first encodes.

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
    ///
    /// # Panics
    ///
    /// When a struct it holds holds itself through an `Option` alone.
    pub fn reaches_itself(&'static self) -> bool {
        *self.reaches_itself.get_or_init(|| {
            let mut walk = Walk::default();
            walk.write(WireShape::Struct(self));
            walk.reaches_outermost
        })
    }
}

const RPC_PREFIX: &str = "acacia.rpc:";

/// The RPC signature id of arguments with these shapes: the hash C#
/// computes over the same text.
///
/// # Panics
///
/// As [`rpc_signature_text`] does.
pub fn rpc_signature_id(arguments: &[WireShape]) -> u64 {
    xxhash_rust::const_xxh3::xxh3_64(rpc_signature_text(arguments).as_bytes())
}

/// The RPC signature text of arguments with these shapes.
///
/// # Panics
///
/// When a struct an argument holds holds itself through an `Option` alone,
/// which C# cannot declare.
pub fn rpc_signature_text(arguments: &[WireShape]) -> String {
    let mut walk = Walk {
        out: String::from(RPC_PREFIX),
        ..Walk::default()
    };
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            walk.out.push(',');
        }
        // Each argument starts outside every struct, as in C#: a write
        // leaves the walk inside none.
        walk.write(*argument);
    }
    walk.out
}

/// One walk over a shape, writing its signature text.
#[derive(Default)]
struct Walk {
    /// The structs the walk is inside, outermost first, each with how many
    /// `Vec`s enclosed it.
    open: Vec<(&'static str, usize)>,
    /// How many `Vec`s enclose the shape being written.
    seqs: usize,
    /// Whether a repeat names the outermost struct.
    reaches_outermost: bool,
    out: String,
}

impl Walk {
    fn write(&mut self, shape: WireShape) {
        match shape {
            WireShape::Text(text) => self.out.push_str(text),
            WireShape::Seq(element) => {
                self.seqs += 1;
                self.wrap("seq", element());
                self.seqs -= 1;
            }
            WireShape::Option(element) => self.wrap("option", element()),
            WireShape::Struct(shape) => {
                if let Some(hops) = self
                    .open
                    .iter()
                    .rev()
                    .position(|(path, _)| *path == shape.path)
                {
                    let (path, seqs) = self.open[self.open.len() - 1 - hops];
                    assert!(
                        self.seqs > seqs,
                        "`{path}` holds itself through an Option alone; a struct cycle must \
                         pass through a Vec, as C# holds a Nullable inline"
                    );
                    write!(self.out, "back<{hops}>").unwrap();
                    self.reaches_outermost |= hops + 1 == self.open.len();
                    return;
                }
                self.open.push((shape.path, self.seqs));
                self.out.push_str("struct<");
                for (index, (name, field)) in shape.fields.iter().enumerate() {
                    if index > 0 {
                        self.out.push(',');
                    }
                    self.out.push_str(name);
                    self.out.push(':');
                    self.write(field());
                }
                self.out.push('>');
                self.open.pop();
            }
        }
    }

    fn wrap(&mut self, kind: &str, element: WireShape) {
        self.out.push_str(kind);
        self.out.push('<');
        self.write(element);
        self.out.push('>');
    }
}

#[cfg(test)]
#[path = "../../tests/rpc/wire/shape.rs"]
mod tests;
