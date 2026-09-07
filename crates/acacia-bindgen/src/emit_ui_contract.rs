use acacia_ui_api::manifest::{types, AbiShape};
use std::fmt::Write;

pub fn emit() -> String {
    let mut text = String::from("// Auto-generated from the canonical acacia-ui-api ABI manifest.\nnamespace Acacia.Engine.UI;\ninternal static class UiAbi\n{\n");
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

#[test]
fn committed_ui_contract_matches_canonical_manifest() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dotnet/Acacia/Engine/UI/UiAbi.g.cs");
    let expected = emit();
    if std::env::var_os("UPDATE_UI_ABI_MANIFEST").is_some() {
        std::fs::write(path, expected).unwrap();
    } else {
        assert_eq!(std::fs::read_to_string(path).unwrap(), expected);
    }
}
