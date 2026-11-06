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
    text.push_str("}\n");
    text
}

#[cfg(test)]
#[path = "tests/emit_ui_contract/mod.rs"]
mod tests;
