use super::*;
use quote::quote;

#[test]
fn tool_registration_keeps_order_and_unique_dimensions() {
    let tokens = tool(
        quote!(
            "acme.brush",
            icon = "assets/brush.png",
            order = 7,
            dimensions = ["2d", "3d", "2d"]
        ),
        quote!(
            impl EditorTool for BrushTool {}
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("order : 7"), "{tokens}");
    assert!(tokens.contains("\"2d\" , \"3d\""), "{tokens}");
}

#[test]
fn asset_preview_provider_accepts_order_and_extensions_without_name() {
    let tokens = asset_preview_provider(
        quote!("acme.wav", order = 5, extensions = [".wav"]),
        quote!(
            impl AssetPreviewProvider for WavePreview {}
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("order : 5"), "{tokens}");
    assert!(tokens.contains("\".wav\""), "{tokens}");
}

#[test]
fn processor_emits_declaration_and_callbacks() {
    let tokens = processor(
        "BuildProcessor",
        quote!(order = 3),
        quote!(
            impl BuildProcessor for MyBuildProcessor {}
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("impl BuildProcessor for MyBuildProcessor"), "{tokens}");
    assert!(tokens.contains("\"buildPreprocess\""), "{tokens}");
    assert!(tokens.contains("run_preprocessor"), "{tokens}");
}

#[test]
fn asset_importer_exports_the_manifest_and_the_plugin_of_its_type() {
    let tokens = importer(
        TokenStream::new(),
        quote!(
            impl Importer for CsvImporter {}
        ),
    )
    .to_string();
    assert!(!tokens.contains("compile_error"), "{tokens}");
    assert!(tokens.contains("impl Importer for CsvImporter"), "{tokens}");
    assert!(
        tokens.contains("static IMPORTER : :: acacia_dylib :: __private :: NativeImporterExport < CsvImporter >"),
        "{tokens}"
    );
    assert!(tokens.contains("fn _acacia_importers ()"), "{tokens}");
    assert!(tokens.contains("export_plugin !"), "{tokens}");
    assert!(tokens.contains("exports : [_acacia_importers]"), "{tokens}");
}

#[test]
fn asset_importer_rejects_arguments_and_other_impls() {
    let with_arguments = importer(
        quote!("acme.csv"),
        quote!(
            impl Importer for CsvImporter {}
        ),
    )
    .to_string();
    assert!(with_arguments.contains("takes no arguments"), "{with_arguments}");

    let other_trait = importer(
        TokenStream::new(),
        quote!(
            impl AssetPostprocessor for CsvImporter {}
        ),
    )
    .to_string();
    assert!(
        other_trait.contains("belongs on a non-generic impl Importer for Type"),
        "{other_trait}"
    );
}
