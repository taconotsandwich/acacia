//! The typed C# accessors of element state.
//!
//! Managed code reads and writes any property through three calls that name it
//! by identifier and carry a `UiPropertyValue`. That is the whole surface, but
//! a script that wants a checkbox's state should not have to build and take
//! apart a value to get a `bool`. This module projects one typed getter and
//! one typed setter from each row of element state, so `TryGetChecked` and
//! `TrySetText` are the row's own name, kinds and access rather than members
//! someone remembers to add.
//!
//! What a row allows decides what is emitted: a getter when it may be read, a
//! setter when it may be written, and one overload per value kind it takes. A
//! row that may be cleared holds a value or nothing, so its accessors are
//! nullable and writing nothing clears it.

use std::fmt::Write as _;

use acacia_ui_api::{STATE_PROPERTIES, UiPropertyAccess, UiPropertyValueKind, UiStateProperty};

use crate::emit_ui_properties::pascal_case;

/// Path of the generated accessors, relative to the managed source root.
pub const CSHARP_PROPERTY_ACCESSORS_PATH: &str = "Engine/UI/UiPresentationProperties.g.cs";

/// How managed code holds one value kind.
struct KindSurface {
    /// The C# type a getter hands out.
    read: &'static str,
    /// What a getter hands out when the read is refused.
    empty: &'static str,
    /// The `UiPropertyValue` member that takes the value apart.
    reader: &'static str,
    /// The C# type a setter takes and the `UiPropertyValue` member that builds
    /// the value from it, when managed code can build one.
    write: Option<(&'static str, &'static str)>,
    /// Whether the kind is a list, which holds nothing by being empty.
    list: bool,
}

/// The managed surface of `kind`.
///
/// A kind with no surface here cannot be carried by a typed accessor, so a row
/// that takes one stops the generator instead of silently losing its members.
fn surface(row: &UiStateProperty, kind: UiPropertyValueKind) -> KindSurface {
    let scalar = |read, reader, factory| KindSurface {
        read,
        empty: "default",
        reader,
        write: Some((read, factory)),
        list: false,
    };
    match kind {
        UiPropertyValueKind::Boolean => scalar("bool", "TryGetBoolean", "Boolean"),
        UiPropertyValueKind::Integer => scalar("long", "TryGetInteger", "Integer"),
        UiPropertyValueKind::Number => scalar("double", "TryGetNumber", "Number"),
        UiPropertyValueKind::AssetId => scalar("Guid", "TryGetAssetId", "AssetId"),
        UiPropertyValueKind::Position2 => scalar("UiPosition2", "TryGetPosition", "Position"),
        UiPropertyValueKind::CollectionKey => scalar("UiCollectionKey", "TryGetKey", "Key"),
        UiPropertyValueKind::Range => scalar("UiTextRange", "TryGetRange", "Range"),
        UiPropertyValueKind::String => KindSurface {
            read: "string",
            empty: "string.Empty",
            reader: "TryGetText",
            write: Some(("string", "Text")),
            list: false,
        },
        UiPropertyValueKind::CollectionKeyList => KindSurface {
            read: "ImmutableArray<UiCollectionKey>",
            empty: "[]",
            reader: "TryGetKeys",
            write: Some(("IReadOnlyList<UiCollectionKey>", "Keys")),
            list: true,
        },
        UiPropertyValueKind::RangeList => KindSurface {
            read: "ImmutableArray<UiTextRange>",
            empty: "[]",
            reader: "TryGetRanges",
            write: Some(("IReadOnlyList<UiTextRange>", "Ranges")),
            list: true,
        },
        UiPropertyValueKind::Rect => KindSurface {
            read: "UiElementRect",
            empty: "default",
            reader: "TryGetRect",
            write: None,
            list: false,
        },
        other => panic!(
            "element state `{}` takes {other:?}, which has no typed C# accessor",
            row.name
        ),
    }
}

/// One typed getter.
fn emit_getter(out: &mut String, row: &UiStateProperty, kind: &KindSurface, optional: bool) {
    let name = pascal_case(row.name);
    let KindSurface {
        read, empty, reader, ..
    } = kind;
    let _ = writeln!(
        out,
        "\n    /// <summary>Read the <c>{}</c> of <paramref name=\"element\"/>.</summary>",
        row.name
    );
    if optional {
        let _ = write!(
            out,
            "    public bool TryGet{name}(UiElementId element, out {read}? value)\n    {{\n        \
             value = null;\n        \
             if (!TryGetControl(element, Control{name}, out UiPropertyValue? read)) return false;\n        \
             if (read is not {{ }} held) return true;\n        \
             if (!held.{reader}(out {read} present)) return false;\n        \
             value = present;\n        \
             return true;\n    }}\n"
        );
    } else {
        let _ = write!(
            out,
            "    public bool TryGet{name}(UiElementId element, out {read} value)\n    {{\n        \
             value = {empty};\n        \
             return TryGetControl(element, Control{name}, out UiPropertyValue? read)\n            \
             && read is {{ }} held && held.{reader}(out value);\n    }}\n"
        );
    }
}

/// One typed setter.
fn emit_setter(out: &mut String, row: &UiStateProperty, kind: &KindSurface, optional: bool) {
    let Some((write, factory)) = kind.write else {
        panic!(
            "element state `{}` is writable but its kind cannot be built in C#",
            row.name
        );
    };
    let name = pascal_case(row.name);
    let _ = writeln!(
        out,
        "\n    /// <summary>Write the <c>{}</c> of <paramref name=\"element\"/>.</summary>",
        row.name
    );
    if optional {
        let _ = write!(
            out,
            "    public bool TrySet{name}(UiElementId element, {write}? value) =>\n        \
             value is {{ }} present\n            \
             ? TrySetControl(element, Control{name}, UiPropertyValue.{factory}(present))\n            \
             : TryClearControl(element, Control{name});\n"
        );
    } else {
        let _ = write!(
            out,
            "    public bool TrySet{name}(UiElementId element, {write} value) =>\n        \
             TrySetControl(element, Control{name}, UiPropertyValue.{factory}(value));\n"
        );
    }
}

/// The C# typed accessors of every element state property.
pub fn emit_csharp_property_accessors() -> (String, String) {
    let mut out = String::new();
    out.push_str("// Auto-generated by acacia-bindgen. Do not edit.\n\n");
    out.push_str("using System.Collections.Immutable;\n\n");
    out.push_str("namespace Acacia.Engine.UI;\n\n");
    out.push_str("/// <summary>\n");
    out.push_str("/// Typed access to element state. Each member is one control row of the\n");
    out.push_str("/// engine's state-property table; a state that may hold nothing reads as\n");
    out.push_str("/// <c>null</c> and is emptied by writing <c>null</c>.\n");
    out.push_str("/// </summary>\n");
    out.push_str("public sealed partial class UiPresentation\n{\n");
    for row in STATE_PROPERTIES {
        if !row.access.allows(UiPropertyAccess::READ) && !row.access.allows(UiPropertyAccess::WRITE) {
            continue;
        }
        let name = pascal_case(row.name);
        let _ = writeln!(out, "    private const uint Control{name} = {};", row.id.value());
    }
    for row in STATE_PROPERTIES {
        for kind in row.kinds {
            let kind = surface(row, *kind);
            // A list holds nothing by being empty, so only a single value
            // needs a way to say it is absent.
            let optional = row.access.allows(UiPropertyAccess::CLEAR) && !kind.list;
            if row.access.allows(UiPropertyAccess::READ) {
                emit_getter(&mut out, row, &kind, optional);
            }
            if row.access.allows(UiPropertyAccess::WRITE) {
                emit_setter(&mut out, row, &kind, optional);
            }
        }
    }
    out.push_str("}\n");
    (CSHARP_PROPERTY_ACCESSORS_PATH.to_string(), out)
}
