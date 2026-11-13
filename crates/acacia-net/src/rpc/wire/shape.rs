//! The layout a [`NetWire`](super::NetWire) type names, and the RPC
//! signature text C# writes for it.
//!
//! A struct's shape holds its fields' shapes, so two structs that hold each
//! other would each contain the other forever. Each shape is therefore built
//! at a level: a struct at `Up<L>` holds its fields' shapes at `L`, and every
//! type at [`Floor`] is [`WireShape::Floor`]. The signature walk keeps a stack
//! of the structs it is inside and names a repeat `back<N>`, `N` counting the
//! structs between the repeat and the one it repeats, exactly as C# does, so
//! it never reads past the first repeat and never reaches the floor unless
//! more than [`MAX_STRUCT_NESTING`] different structs nest.

use std::marker::PhantomData;

use super::MAX_SIGNATURE_BYTES;

/// How a type goes in an RPC signature.
pub enum WireShape {
    /// Fixed text: a primitive, an enum, an engine type.
    Text(&'static str),
    /// A sequence of the element: `seq<element>`.
    Seq(&'static WireShape),
    /// An optional element: `option<element>`.
    Option(&'static WireShape),
    /// A struct: `struct<Name:type,...>`, or `back<N>` inside itself.
    Struct(WireStruct),
    /// A type nested more than [`MAX_STRUCT_NESTING`] structs deep, which
    /// cannot be named.
    Floor,
}

/// A struct's shape.
pub struct WireStruct {
    /// The Rust path that tells this struct from every other.
    pub path: &'static str,
    /// Each field's C# name and shape, in declaration order.
    pub fields: &'static [(&'static str, &'static WireShape)],
}

/// The level at which every type's shape is [`WireShape::Floor`].
pub struct Floor;

/// One struct level above `L`.
pub struct Up<L>(PhantomData<L>);

type Up4<L> = Up<Up<Up<Up<L>>>>;
type Up16<L> = Up4<Up4<Up4<Up4<L>>>>;

/// The level an RPC argument's shape is built at: one level above the
/// [`MAX_STRUCT_NESTING`] that structs may fill, so the innermost of them
/// still builds its fields above the floor.
pub type Top = Up<Up16<Up16<Floor>>>;

/// How many different structs may nest inside one another in an RPC
/// argument.
pub const MAX_STRUCT_NESTING: usize = 32;

const RPC_PREFIX: &[u8] = b"acacia.rpc:";

/// The RPC signature id of arguments with these shapes: the hash C#
/// computes over the same text.
pub const fn rpc_signature_id(arguments: &[&WireShape]) -> u64 {
    let signature = rpc_signature(arguments);
    let (text, _) = signature.text.split_at(signature.length);
    xxhash_rust::const_xxh3::xxh3_64(text)
}

/// The RPC signature text of arguments with these shapes.
pub fn rpc_signature_text(arguments: &[&WireShape]) -> String {
    let signature = rpc_signature(arguments);
    String::from_utf8(signature.text[..signature.length].to_vec()).unwrap()
}

/// Whether the struct `shape` holds itself, directly or through other
/// structs, so its codec counts levels as C# does. Panics, which in a const
/// is a compile error, when C# could not name the shape.
pub const fn reaches_itself(shape: &WireShape) -> bool {
    write(shape, None, 0, &mut Signature::new())
}

const fn rpc_signature(arguments: &[&WireShape]) -> Signature {
    let mut signature = Signature::new();
    signature.push(RPC_PREFIX);
    let mut index = 0;
    while index < arguments.len() {
        if index > 0 {
            signature.push(b",");
        }
        // Each argument starts outside every struct, as in C#.
        write(arguments[index], None, 0, &mut signature);
        index += 1;
    }
    signature
}

struct Signature {
    text: [u8; MAX_SIGNATURE_BYTES],
    length: usize,
}

impl Signature {
    const fn new() -> Self {
        Self {
            text: [0; MAX_SIGNATURE_BYTES],
            length: 0,
        }
    }

    const fn push(&mut self, text: &[u8]) {
        assert!(
            self.length + text.len() <= MAX_SIGNATURE_BYTES,
            "RPC signature is longer than MAX_SIGNATURE_BYTES"
        );
        let mut index = 0;
        while index < text.len() {
            self.text[self.length + index] = text[index];
            index += 1;
        }
        self.length += text.len();
    }

    const fn push_number(&mut self, mut value: usize) {
        let mut digits = [0; 20];
        let mut count = 0;
        loop {
            digits[count] = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        while count > 0 {
            count -= 1;
            self.push(&[digits[count]]);
        }
    }
}

/// A struct the walk is inside, innermost first.
struct Open<'a> {
    path: &'static str,
    /// How many sequences and options enclose it.
    indirection: usize,
    outer: Option<&'a Open<'a>>,
}

/// Writes `shape` inside the structs `open`, under `indirection` sequences
/// and options. Returns whether a repeat names the outermost open struct.
const fn write(
    shape: &WireShape,
    open: Option<&Open<'_>>,
    indirection: usize,
    out: &mut Signature,
) -> bool {
    match shape {
        WireShape::Text(text) => {
            out.push(text.as_bytes());
            false
        }
        WireShape::Seq(element) => {
            assert!(
                !matches!(element, WireShape::Seq(_)),
                "a Vec directly inside a Vec cannot be sent; wrap the inner Vec in a struct"
            );
            out.push(b"seq<");
            let reaches = write(element, open, indirection + 1, out);
            out.push(b">");
            reaches
        }
        WireShape::Option(element) => {
            out.push(b"option<");
            let reaches = write(element, open, indirection + 1, out);
            out.push(b">");
            reaches
        }
        WireShape::Struct(shape) => {
            let mut hops = 0;
            let mut at = open;
            while let Some(enclosing) = at {
                if same(enclosing.path, shape.path) {
                    assert!(
                        enclosing.indirection != indirection,
                        "a struct can hold its own type only through a Vec or Option"
                    );
                    out.push(b"back<");
                    out.push_number(hops);
                    out.push(b">");
                    return enclosing.outer.is_none();
                }
                hops += 1;
                at = enclosing.outer;
            }
            let inner = Open {
                path: shape.path,
                indirection,
                outer: open,
            };
            out.push(b"struct<");
            let mut reaches = false;
            let mut index = 0;
            while index < shape.fields.len() {
                let (name, field) = shape.fields[index];
                if index > 0 {
                    out.push(b",");
                }
                out.push(name.as_bytes());
                out.push(b":");
                reaches |= write(field, Some(&inner), indirection, out);
                index += 1;
            }
            out.push(b">");
            reaches
        }
        WireShape::Floor => panic!("more than 32 different NetWire structs nest in one another"),
    }
}

const fn same(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
#[path = "../../tests/rpc/wire/shape.rs"]
mod tests;
