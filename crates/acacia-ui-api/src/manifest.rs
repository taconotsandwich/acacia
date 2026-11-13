//! The checked ABI manifest: one text description of every byte this crate
//! puts on the wire.
//!
//! Every entry is generated from the Rust declaration itself. Sizes,
//! alignments, field offsets, and union payload offsets are read back from the
//! compiler, and variants, bits, and constraints come from the same macro
//! expansion that emits the codec, so the manifest cannot describe a layout
//! the compiler does not produce.
//!
//! The manifest also lists the event table: which `(event, phase)` pairs are
//! published and the payload shape each carries. That table is data rather
//! than layout, but a decoder is generated from it, so a row that moves is a
//! wire change like any other.
//!
//! `abi/manifest.txt` is the committed copy. A unit test regenerates the
//! manifest and fails when the two differ, so no record, field, variant,
//! element type, discriminant, or integer width can change without the change
//! showing up in review.

mod registry;

pub use registry::types;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::abi::{
    AbiConstraint, AbiEnum, AbiFieldDesc, AbiId, AbiMask, AbiRecord, AbiType, AbiUnion,
    AbiVariantDesc, UI_ABI_SCHEMA_VERSION,
};

/// Path of the committed manifest, relative to the crate root.
pub const MANIFEST_PATH: &str = "abi/manifest.txt";

/// How one named wire type is shaped.
#[derive(Clone, Copy, Debug)]
pub enum AbiShape {
    /// A scalar of one explicit width. Its name is its width.
    Primitive { constraint: Option<AbiConstraint> },
    /// A record that names bytes in the owning message arena rather than
    /// carrying them inline.
    Reference { fields: &'static [AbiFieldDesc] },
    /// A transparent newtype over one explicit integer width.
    Id { repr: &'static str },
    /// A bit mask over one explicit integer width.
    Mask {
        repr: &'static str,
        bits: &'static [(&'static str, u32)],
    },
    /// A fieldless enum with explicit discriminants.
    Enum {
        repr: &'static str,
        variants: &'static [AbiVariantDesc],
    },
    /// A fixed-size struct with ordered, concretely typed fields.
    Record { fields: &'static [AbiFieldDesc] },
    /// A discriminant beside a fixed payload block.
    Union {
        discriminant: &'static str,
        payload_offset: u32,
        payload_size: u32,
        variants: &'static [AbiVariantDesc],
    },
}

/// One manifest entry: a named wire type and the layout facts behind it.
#[derive(Clone, Copy, Debug)]
pub struct AbiTypeDesc {
    pub name: &'static str,
    pub size: u32,
    pub align: u32,
    pub shape: AbiShape,
}

impl AbiTypeDesc {
    /// Keyword this entry is written with.
    pub fn keyword(&self) -> &'static str {
        match self.shape {
            AbiShape::Primitive { .. } => "primitive",
            AbiShape::Reference { .. } => "reference",
            AbiShape::Id { .. } => "id",
            AbiShape::Mask { .. } => "mask",
            AbiShape::Enum { .. } => "enum",
            AbiShape::Record { .. } => "record",
            AbiShape::Union { .. } => "union",
        }
    }

    /// Every other manifest type this one names.
    pub fn dependencies(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        match self.shape {
            AbiShape::Primitive { .. } => {}
            AbiShape::Id { repr } | AbiShape::Mask { repr, .. } | AbiShape::Enum { repr, .. } => {
                names.push(repr);
            }
            AbiShape::Reference { fields } | AbiShape::Record { fields } => {
                for field in fields {
                    names.push(field.ty);
                    if let Some(element) = field.element {
                        names.push(element);
                    }
                }
            }
            AbiShape::Union {
                discriminant,
                variants,
                ..
            } => {
                names.push(discriminant);
                for variant in variants {
                    if let Some(payload) = variant.payload {
                        names.push(payload);
                    }
                    if let Some(element) = variant.element {
                        names.push(element);
                    }
                }
            }
        }
        names
    }
}

/// Whether a type's bytes stand alone or point into the owning message arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiLifetime {
    /// Every byte of the value is inside the record.
    Inline,
    /// The value names bytes elsewhere in the owning message arena.
    Arena,
}

impl AbiLifetime {
    fn label(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Arena => "arena",
        }
    }
}

// ---------------------------------------------------------------------------
// Registry constructors
// ---------------------------------------------------------------------------

/// Describe a scalar of one explicit width.
pub fn primitive<T: AbiType>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Primitive {
            constraint: T::ABI_CONSTRAINT,
        },
    }
}

/// Describe an arena reference.
pub fn reference<T: AbiRecord>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Reference {
            fields: T::ABI_FIELDS,
        },
    }
}

/// Describe a stable identifier.
pub fn identifier<T: AbiId>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Id { repr: T::ABI_REPR },
    }
}

/// Describe a bit mask.
pub fn mask<T: AbiMask>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Mask {
            repr: T::ABI_REPR,
            bits: T::ABI_BITS,
        },
    }
}

/// Describe a fieldless enum.
pub fn enumeration<T: AbiEnum>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Enum {
            repr: T::ABI_REPR,
            variants: T::ABI_VARIANTS,
        },
    }
}

/// Describe a record.
pub fn record<T: AbiRecord>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Record {
            fields: T::ABI_FIELDS,
        },
    }
}

/// Describe a tagged union.
pub fn union_of<T: AbiUnion>() -> AbiTypeDesc {
    AbiTypeDesc {
        name: T::ABI_NAME,
        size: T::ABI_SIZE,
        align: T::ABI_ALIGN,
        shape: AbiShape::Union {
            discriminant: T::ABI_DISCRIMINANT,
            payload_offset: T::ABI_PAYLOAD_OFFSET,
            payload_size: T::ABI_PAYLOAD_SIZE,
            variants: T::ABI_VARIANTS,
        },
    }
}

// ---------------------------------------------------------------------------
// Lifetimes
// ---------------------------------------------------------------------------

/// Resolve every type's lifetime. An arena reference is arena-bound, and so is
/// anything that reaches one through a field, an element type, or a union
/// payload.
pub fn lifetimes(types: &[AbiTypeDesc]) -> BTreeMap<&'static str, AbiLifetime> {
    let mut resolved: BTreeMap<&'static str, AbiLifetime> = types
        .iter()
        .map(|desc| {
            let lifetime = match desc.shape {
                AbiShape::Reference { .. } => AbiLifetime::Arena,
                _ => AbiLifetime::Inline,
            };
            (desc.name, lifetime)
        })
        .collect();

    loop {
        let mut changed = false;
        for desc in types {
            if resolved.get(desc.name) == Some(&AbiLifetime::Arena) {
                continue;
            }
            let reaches_arena = desc
                .dependencies()
                .into_iter()
                .any(|name| resolved.get(name) == Some(&AbiLifetime::Arena));
            if reaches_arena {
                resolved.insert(desc.name, AbiLifetime::Arena);
                changed = true;
            }
        }
        if !changed {
            return resolved;
        }
    }
}

// ---------------------------------------------------------------------------
// Emission
// ---------------------------------------------------------------------------

fn constraint_label(constraint: AbiConstraint) -> &'static str {
    match constraint {
        AbiConstraint::Boolean => "boolean",
        AbiConstraint::Reserved => "reserved",
        AbiConstraint::Finite => "finite",
        AbiConstraint::UnitInterval => "unit_interval",
        AbiConstraint::NonNegative => "non_negative",
    }
}

fn lifetime_of(resolved: &BTreeMap<&'static str, AbiLifetime>, name: &str) -> AbiLifetime {
    resolved.get(name).copied().unwrap_or(AbiLifetime::Inline)
}

fn write_fields(
    out: &mut String,
    fields: &[AbiFieldDesc],
    resolved: &BTreeMap<&'static str, AbiLifetime>,
) {
    for field in fields {
        let _ = write!(out, "  field {}: {}", field.name, field.ty);
        if let Some(element) = field.element {
            let _ = write!(out, " element={element}");
        }
        let _ = write!(
            out,
            " offset={} size={} align={}",
            field.offset, field.size, field.align
        );
        if let Some(constraint) = field.constraint {
            let _ = write!(out, " constraint={}", constraint_label(constraint));
        }
        let mut lifetime = lifetime_of(resolved, field.ty);
        if let Some(element) = field.element
            && lifetime_of(resolved, element) == AbiLifetime::Arena
        {
            lifetime = AbiLifetime::Arena;
        }
        let _ = writeln!(out, " lifetime={}", lifetime.label());
    }
}

fn write_variants(out: &mut String, variants: &[AbiVariantDesc]) {
    for variant in variants {
        let _ = write!(out, "  variant {} = {}", variant.name, variant.discriminant);
        if let Some(payload) = variant.payload {
            let _ = write!(out, " payload={payload}");
            if let Some(element) = variant.element {
                let _ = write!(out, " element={element}");
            }
        }
        out.push('\n');
    }
}

fn write_type(
    out: &mut String,
    desc: &AbiTypeDesc,
    resolved: &BTreeMap<&'static str, AbiLifetime>,
) {
    let _ = write!(
        out,
        "{} {} size={} align={}",
        desc.keyword(),
        desc.name,
        desc.size,
        desc.align
    );
    match desc.shape {
        AbiShape::Primitive { constraint } => {
            if let Some(constraint) = constraint {
                let _ = write!(out, " constraint={}", constraint_label(constraint));
            }
        }
        AbiShape::Id { repr } | AbiShape::Mask { repr, .. } | AbiShape::Enum { repr, .. } => {
            let _ = write!(out, " repr={repr}");
        }
        AbiShape::Reference { .. } | AbiShape::Record { .. } => {}
        AbiShape::Union {
            discriminant,
            payload_offset,
            payload_size,
            ..
        } => {
            let _ = write!(
                out,
                " discriminant={discriminant} payload_offset={payload_offset} payload_size={payload_size}"
            );
        }
    }
    let _ = writeln!(
        out,
        " lifetime={}",
        lifetime_of(resolved, desc.name).label()
    );

    match desc.shape {
        AbiShape::Primitive { .. } => {}
        AbiShape::Id { .. } => {}
        AbiShape::Mask { bits, .. } => {
            for (name, value) in bits {
                let _ = writeln!(out, "  bit {name} = 0x{value:08x}");
            }
        }
        AbiShape::Enum { variants, .. } | AbiShape::Union { variants, .. } => {
            write_variants(out, variants);
        }
        AbiShape::Reference { fields } | AbiShape::Record { fields } => {
            write_fields(out, fields, resolved);
        }
    }
}

/// Render the whole manifest.
pub fn emit() -> String {
    let entries = types();
    let resolved = lifetimes(&entries);

    let mut out = String::new();
    out.push_str("# acacia-ui-api ABI manifest\n");
    out.push_str("#\n");
    out.push_str("# Generated from the Rust declarations by acacia_ui_api::manifest::emit.\n");
    out.push_str("# Regenerate with:\n");
    out.push_str("#     UPDATE_UI_ABI_MANIFEST=1 cargo test -p acacia-ui-api\n");
    out.push_str("#\n");
    out.push_str("# Offsets, sizes, and alignments are read back from the compiler, so this\n");
    out.push_str("# file changes whenever the bytes on the wire change.\n");
    out.push('\n');
    let _ = writeln!(out, "schema_version {UI_ABI_SCHEMA_VERSION}");
    let _ = writeln!(out, "types {}", entries.len());

    let _ = writeln!(out, "events {}", crate::action::UI_EVENT_TABLE.len());

    for desc in &entries {
        out.push('\n');
        write_type(&mut out, desc, &resolved);
    }

    out.push('\n');
    for row in crate::action::UI_EVENT_TABLE {
        let _ = writeln!(
            out,
            "event {:?} {:?} payload={:?}",
            row.id, row.phase, row.payload
        );
    }
    out
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
