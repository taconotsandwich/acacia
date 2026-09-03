//! The canonical JSON manifest's document contract: whatever order the registry
//! hands its entries back in, the document lists them sorted and spells its
//! object keys in sorted order, so two renderings compare as bytes.

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use super::{ScriptManifestJson, SCRIPT_MANIFEST_JSON_SCHEMA};
use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields};
use crate::abi::SCRIPT_ABI_REVISION;
use crate::callbacks::Update;
use crate::ctx::ScriptCtx;
use crate::registry::NativeDataRegistry;
use crate::test_support::{record, registry_of};

/// Give a fixture the trivial (no authored `#[field]`s) deserialize impl.
macro_rules! nofields {
    ($ty:ty) => {
        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(
                &mut self,
                _fields: &AuthoredScriptFields,
            ) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }
    };
}

#[derive(Default, Clone)]
struct Zulu {
    ticks: u32,
}

nofields!(Zulu);

impl Update for Zulu {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}

#[derive(Default, Clone)]
struct Alpha;

nofields!(Alpha);

#[test]
fn canonical_document_sorts_scripts_and_object_keys() {
    let records = [
        record!(Zulu, "fixture::Zulu"),
        record!(Alpha, "fixture::Alpha"),
    ];
    let scripts = registry_of(&records);
    let data = NativeDataRegistry::new();

    let document = ScriptManifestJson::from_registries(&scripts, &data);

    assert_eq!(document.schema, SCRIPT_MANIFEST_JSON_SCHEMA);
    assert_eq!(document.abi_revision, SCRIPT_ABI_REVISION);
    assert!(document.data.is_empty());
    let names = document
        .scripts
        .iter()
        .map(|script| script.name.to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["fixture::Alpha", "fixture::Zulu"]);

    // Only `Zulu` implements `Update`, so the two entries carry different
    // masks - a rendering that paired a name with the wrong record shows here.
    assert_eq!(document.scripts[0].callback_mask, 0);
    assert_ne!(document.scripts[1].callback_mask, 0);

    let text = document
        .to_canonical_json()
        .expect("canonical text renders");
    let keys = ["abi_revision", "data", "schema", "scripts"];
    let positions = keys.map(|key| {
        text.find(&format!("\"{key}\""))
            .unwrap_or_else(|| panic!("{key} missing from {text}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "top-level keys are not sorted: {text}"
    );

    // The renderer is a pure function of the tables, so a second rendering of
    // the same document is byte-identical.
    assert_eq!(
        text,
        ScriptManifestJson::from_registries(&scripts, &data)
            .to_canonical_json()
            .expect("canonical text renders")
    );
}
