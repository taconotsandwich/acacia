use acacia_ui_api::manifest::{AbiShape, types};
use std::fmt::Write;

pub fn emit() -> String {
    let mut text = String::from(
        "// Auto-generated from the canonical acacia-ui-api ABI manifest.\nnamespace Acacia.Engine.UI;\ninternal static class UiAbi\n{\n",
    );
    writeln!(
        text,
        "    internal const uint Schema = {};",
        acacia_ui_api::UI_ABI_SCHEMA_VERSION
    )
    .unwrap();
    for entry in types() {
        if !entry.name.starts_with("Ui") {
            continue;
        }
        writeln!(text, "    internal static class {}\n    {{\n        internal const int Size = {};\n        internal const int Align = {};", entry.name, entry.size, entry.align).unwrap();
        match entry.shape {
            AbiShape::Record { fields } | AbiShape::Reference { fields } => {
                for field in fields {
                    writeln!(
                        text,
                        "        internal const int @{} = {};",
                        field.name, field.offset
                    )
                    .unwrap();
                }
            }
            AbiShape::Union {
                payload_offset,
                variants,
                ..
            } => {
                writeln!(
                    text,
                    "        internal const int Payload = {payload_offset};"
                )
                .unwrap();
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
            _ => {}
        }
        text.push_str("    }\n");
    }
    emit_event_table(&mut text);
    text.push_str("}\n");
    for (name, summary) in [
        ("UiEventId", "What a semantic UI action is about."),
        ("UiEventPhase", "Which stage of an event an action reports."),
        ("UiCommandError", "Why the UI refused a command."),
        (
            "UiPropertyValueKind",
            "Which payload a <see cref=\"UiPropertyValue\"/> carries.",
        ),
        (
            "UiLengthPercentageUnit",
            "The unit a length is expressed in. A unit whose meaning depends on the element it lands on is refused by the write rather than resolved later.",
        ),
    ] {
        emit_public_enum(&mut text, name, summary);
    }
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

/// One manifest enum as the public C# enum scripts read.
fn emit_public_enum(text: &mut String, name: &str, summary: &str) {
    let entry = types()
        .into_iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("the manifest declares {name}"));
    let AbiShape::Enum { variants, .. } = entry.shape else {
        panic!("{name} is an enum");
    };
    writeln!(
        text,
        "\n/// <summary>{summary}</summary>\npublic enum {name} : uint\n{{"
    )
    .unwrap();
    for variant in variants {
        writeln!(text, "    {} = {},", variant.name, variant.discriminant).unwrap();
    }
    text.push_str("}\n");
}

#[cfg(test)]
#[path = "tests/emit_ui_contract/mod.rs"]
mod tests;
