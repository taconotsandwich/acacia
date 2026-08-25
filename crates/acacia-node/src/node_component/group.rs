//! Multi-key field conversions for derived component descriptors.
//!
//! [`DescriptorField`](super::DescriptorField) covers one struct field on one
//! authored key. The hand-written descriptors also fan a single field across
//! several keys: a colour becomes four scalars, a viewport becomes four, and a
//! tagged enum becomes a type key plus the keys its variants carry — where a
//! key a variant does not carry is simply absent from the encoded table.
//! [`DescriptorFieldGroup`] is the conversion for those fields. It owns the key
//! names, the per-key schema, the per-key missing-value defaults and the
//! conversion to and from the Rust field's type, so the derive still generates
//! the whole registration from the field list.
//!
//! The implementation lives on an adapter type, named by
//! `#[node_component(group = ...)]`, rather than on the field's own type. It
//! has to: one Rust type fans out differently in different components —
//! `[f32; 4]` is `R`/`G`/`B`/`A` under a colour and `X`/`Y`/`Z`/`W` under a
//! vector — and the field's type is often foreign to the crate that authors the
//! component, which the orphan rule would otherwise put out of reach. A type
//! that fans out only one way is its own adapter, with `Value = Self`.

use acacia_api_desc::FieldDescriptor;
use acacia_binary::Table;

use super::DescriptorField;
use crate::error::NodeError;

/// A field type that occupies several authored keys.
pub trait DescriptorFieldGroup {
    /// The Rust field type this group transcodes.
    type Value;

    /// The authored keys this group occupies, in descriptor order.
    ///
    /// `field` and `display` are the field's own wire and display names. A
    /// group that suffixes them builds `{field}{suffix}` and `{display}
    /// {suffix}`; a group whose hand-written keys were named absolutely keeps
    /// those names and uses the arguments only where the corpus did.
    ///
    /// Implementations name the second parameter `_display`: a non-authoring
    /// build carries no display names, so `field_descriptor!` drops that
    /// argument and the binding would otherwise read as unused.
    fn group_fields(field: &str, display: &str) -> Vec<FieldDescriptor>;

    /// Write the keys this value carries. A key the value does not carry is
    /// left out of the table, which is how the hand-written encoders spelled
    /// per-variant presence.
    fn encode_group(value: &Self::Value, field: &str, table: &mut Table);

    /// Read the value back from whichever of the keys are present. Every key
    /// falls back to its own default, so a table carrying none of them still
    /// decodes.
    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError>;
}

/// Read one key of a group, falling back to the value that key takes when the
/// authored table omits it. The per-key shape every hand-written fan-out
/// decoder repeats.
pub fn group_key<T: DescriptorField>(
    component: &str,
    key: &str,
    table: &Table,
    default: T,
) -> Result<T, NodeError> {
    match table.get(key) {
        Some(value) => T::decode_field(component, key, value),
        None => Ok(default),
    }
}

/// Write the keys a group contributes to a component's authored default: what
/// its decoder makes of an empty table, encoded back.
///
/// A group spells its per-key defaults once, in its decoder, so the table a
/// freshly added component starts from cannot drift from the value a node file
/// carrying none of those keys loads as.
pub fn encode_group_default<G: DescriptorFieldGroup>(
    component: &str,
    field: &str,
    table: &mut Table,
) {
    // Guaranteed by the trait: every key of a group falls back to its own
    // default, so an empty table is always decodable.
    let value = G::decode_group(component, field, &Table::new())
        .expect("a field group decodes an empty table into its per-key defaults");
    G::encode_group(&value, field, table);
}
use alloc::vec::Vec;
