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
