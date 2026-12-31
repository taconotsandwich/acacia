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
fn tool_registration_refuses_every_builtin_tool_id_and_allows_distinct_ids() {
    for id in ["select", "move", "rotate", "scale", "universal", "rect"] {
        let tokens = tool(
            quote!(#id, icon = "assets/tool.png"),
            quote!(
                impl EditorTool for BuiltinConflict {}
            ),
        )
        .to_string();
        assert!(
            tokens.contains("compile_error") && tokens.contains("Built-in tool ids cannot be redeclared"),
            "{id}: {tokens}"
        );
    }
    for id in ["Select", "universal.custom", "rect-tool"] {
        let tokens = tool(
            quote!(#id, icon = "assets/tool.png"),
            quote!(
                impl EditorTool for AllowedTool {}
            ),
        )
        .to_string();
        assert!(!tokens.contains("compile_error"), "{id}: {tokens}");
    }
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
fn asset_preview_provider_accepts_optional_leading_dot_and_rejects_malformed_extensions() {
    let valid = asset_preview_provider(
        quote!("acme.audio", extensions = ["wav", ".OGG", "tsv-1_2"]),
        quote!(
            impl AssetPreviewProvider for AudioPreview {}
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("\"wav\""), "{valid}");
    assert!(valid.contains("\".OGG\""), "{valid}");
    assert!(valid.contains("\"tsv-1_2\""), "{valid}");

    for bad in ["", ".", "..wav", ".tar.gz", "tar.gz", " .wav", ".wav "] {
        let invalid = asset_preview_provider(
            quote!("acme.bad", extensions = [#bad]),
            quote!(
                impl AssetPreviewProvider for BadPreview {}
            ),
        )
        .to_string();
        assert!(
            invalid.contains("compile_error"),
            "expected compile_error for extension {bad:?}, got: {invalid}"
        );
    }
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
    assert!(tokens.contains("order : 3"), "{tokens}");
}
