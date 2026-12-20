use acacia_ui_api::manifest::{AbiShape, types};
use acacia_ui_api::{AbiVariantDesc, UIEventRow};
use std::fmt::Write;

pub fn emit() -> String {
    let mut text = String::from(
        "// Auto-generated from the canonical acacia-ui-api ABI manifest.\nnamespace Acacia.Engine.UI;\ninternal static class UIAbi\n{\n",
    );
    writeln!(
        text,
        "    internal const uint Schema = {};",
        acacia_ui_api::UI_ABI_SCHEMA_VERSION
    )
    .unwrap();
    for entry in types() {
        if !entry.name.starts_with("UI") {
            continue;
        }
        writeln!(text, "    internal static class {}\n    {{\n        internal const int Size = {};\n        internal const int Align = {};", entry.name, entry.size, entry.align).unwrap();
        match entry.shape {
            AbiShape::Record { fields } | AbiShape::Reference { fields } => {
                for field in fields {
                    writeln!(text, "        internal const int @{} = {};", field.name, field.offset).unwrap();
                }
            }
            AbiShape::Union {
                payload_offset,
                variants,
                ..
            } => {
                writeln!(text, "        internal const int Payload = {payload_offset};").unwrap();
                for variant in variants {
                    writeln!(
                        text,
                        "        internal const uint {} = {};",
                        variant.name, variant.discriminant
                    )
                    .unwrap();
                }
            }
            AbiShape::Enum { variants, .. } => {
                for variant in variants {
                    writeln!(
                        text,
                        "        internal const uint {} = {};",
                        variant.name, variant.discriminant
                    )
                    .unwrap();
                }
            }
            AbiShape::Mask { bits, .. } => {
                let all_bits = bits.iter().fold(0u32, |acc, &(_, value)| acc | value);
                writeln!(text, "        internal const uint AllBits = {all_bits};").unwrap();
                for &(bit, value) in bits {
                    writeln!(text, "        internal const uint {} = {};", pascal_case(bit), value).unwrap();
                }
            }
            _ => {}
        }
        text.push_str("    }\n");
    }
    emit_event_table(&mut text);
    text.push_str("}\n");
    for (visibility, name, summary) in [
        ("internal", "UIEventId", "Internal wire identifier for a UI event."),
        ("internal", "UIEventPhase", "Internal wire stage for a UI event."),
        (
            "internal",
            "UIActionPayloadKind",
            "Internal wire payload kind for a UI event record.",
        ),
        (
            "public",
            "UIDispatchPhase",
            "Which part of DOM dispatch delivered an event.",
        ),
        (
            "public",
            "UIWheelDeltaMode",
            "Unit of the horizontal and vertical wheel deltas.",
        ),
        ("public", "UICommandError", "Why the UI refused a command."),
        (
            "internal",
            "UIPropertyValueKind",
            "Which payload a <see cref=\"UIPropertyValue\"/> carries.",
        ),
        (
            "public",
            "UILengthPercentageUnit",
            "The unit a length is expressed in. A unit whose meaning depends on the element it lands on is refused by the write rather than resolved later.",
        ),
        (
            "public",
            "UIPointerType",
            "Which kind of device produced a pointer action.",
        ),
        ("public", "UIPointerButton", "The one button a pointer action is about."),
        ("internal", "UICursorIcon", "The shape a window's pointer takes."),
    ] {
        emit_enum(&mut text, visibility, name, summary);
    }
    emit_public_mask(
        &mut text,
        "UIPointerButtons",
        "Every pointer button held down when an action occurred.",
    );
    emit_event_propagation(&mut text);
    text
}

/// The `(event, phase) -> payload` lookup, one case per row of the event
/// table, so the managed decoder accepts exactly the pairs the UI publishes.
fn emit_event_table(text: &mut String) {
    text.push_str(
        "    /// <summary>The payload an event carries at a phase, when that pair is published.</summary>\n    internal static bool TryEventPayload(uint @event, uint phase, out uint payload)\n    {\n        switch ((@event, phase))\n        {\n",
    );
    for row in acacia_ui_api::UI_EVENT_TABLE {
        writeln!(
            text,
            "            case ({}, {}): payload = {}; return true;",
            row.id.to_u32(),
            row.phase.to_u32(),
            row.payload.to_u32()
        )
        .unwrap();
    }
    text.push_str("            default: payload = 0; return false;\n        }\n    }\n");
}

/// `UIEventIdExtensions`: the twins of `UIEventId::bubbles`,
/// `UIEventId::composed` and `UIEventId::cancelable`, one case per row of
/// the event table that answers true, so a pair the UI does not publish
/// answers false.
fn emit_event_propagation(text: &mut String) {
    text.push_str(concat!(
        "\n/// <summary>How a published UI event travels, from the engine's event table.</summary>\n",
        "internal static class UIEventIdExtensions\n{\n",
    ));
    emit_event_flag(text, "Bubbles", "bubbles", |row| row.bubbles);
    text.push('\n');
    emit_event_flag(text, "Composed", "is composed", |row| row.composed);
    text.push('\n');
    emit_event_flag(text, "Cancelable", "is cancelable", |row| row.cancelable);
    text.push('\n');
    emit_event_names(text);
    text.push_str("}\n");
}

fn emit_event_names(text: &mut String) {
    let name = |variants: &[AbiVariantDesc], value: u32| {
        variants
            .iter()
            .find(|variant| variant.discriminant == value)
            .map(|variant| variant.name)
            .unwrap_or_else(|| panic!("the manifest names value {value}"))
    };
    let (ids, phases) = (enum_variants("UIEventId"), enum_variants("UIEventPhase"));
    text.push_str(concat!(
        "    /// <summary>Canonical lowercase DOM event name for the wire event and phase.</summary>\n",
        "    internal static string EventName(this UIEventId id, UIEventPhase phase) => (id, phase) switch\n",
        "    {\n",
    ));
    for row in acacia_ui_api::UI_EVENT_NAMES {
        writeln!(
            text,
            "        (UIEventId.{}, UIEventPhase.{}) => \"{}\",",
            name(ids, row.id.to_u32()),
            name(phases, row.phase.to_u32()),
            row.name
        )
        .unwrap();
    }
    text.push_str("        _ => string.Empty,\n    };\n");
}

/// One `UIEventId` extension method, `method`, saying whether the published
/// event at a phase `does`: true for the event table rows `answers` picks.
fn emit_event_flag(text: &mut String, method: &str, does: &str, answers: fn(&UIEventRow) -> bool) {
    let name = |variants: &[AbiVariantDesc], value: u32| {
        variants
            .iter()
            .find(|variant| variant.discriminant == value)
            .map(|variant| variant.name)
            .unwrap_or_else(|| panic!("the manifest names value {value}"))
    };
    let (ids, phases) = (enum_variants("UIEventId"), enum_variants("UIEventPhase"));
    writeln!(
        text,
        "    /// <summary>Whether the published event at <paramref name=\"phase\"/> {does}.</summary>"
    )
    .unwrap();
    writeln!(
        text,
        "    internal static bool {method}(this UIEventId id, UIEventPhase phase) => (id, phase) switch\n    {{"
    )
    .unwrap();
    for row in acacia_ui_api::UI_EVENT_TABLE.iter().filter(|row| answers(row)) {
        writeln!(
            text,
            "        (UIEventId.{}, UIEventPhase.{}) => true,",
            name(ids, row.id.to_u32()),
            name(phases, row.phase.to_u32())
        )
        .unwrap();
    }
    text.push_str("        _ => false,\n    };\n");
}

/// The variants of one manifest enum.
fn enum_variants(name: &str) -> &'static [AbiVariantDesc] {
    let entry = types()
        .into_iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("the manifest declares {name}"));
    let AbiShape::Enum { variants, .. } = entry.shape else {
        panic!("{name} is an enum");
    };
    variants
}

/// One manifest enum as a C# enum with `visibility`.
fn emit_enum(text: &mut String, visibility: &str, name: &str, summary: &str) {
    let variants = enum_variants(name);
    writeln!(
        text,
        "\n/// <summary>{summary}</summary>\n{visibility} enum {name} : uint\n{{"
    )
    .unwrap();
    for variant in variants {
        writeln!(text, "    {} = {},", variant.name, variant.discriminant).unwrap();
    }
    text.push_str("}\n");
}

/// One manifest bit mask as a public `[Flags]` C# enum.
fn emit_public_mask(text: &mut String, name: &str, summary: &str) {
    let entry = types()
        .into_iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("the manifest declares {name}"));
    let AbiShape::Mask { bits, .. } = entry.shape else {
        panic!("{name} is a mask");
    };
    writeln!(
        text,
        "\n/// <summary>{summary}</summary>\n[Flags]\npublic enum {name} : uint\n{{\n    None = 0,"
    )
    .unwrap();
    for &(bit, value) in bits {
        let expr = if value.is_power_of_two() {
            format!("1u << {}", value.trailing_zeros())
        } else {
            format!("0x{value:08X}u")
        };
        writeln!(text, "    {} = {expr},", pascal_case(bit)).unwrap();
    }
    text.push_str("}\n");
}

/// Uppercase `SCREAMING_SNAKE` mask identifiers converted into C# PascalCase.
fn pascal_case(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/emit_ui_contract/mod.rs"]
mod tests;
