use super::*;
use acacia_editor::presentation::assets::selected_asset;

#[test]
fn css_asset_selection_yields_source_text_preview() {
    let temp = tempfile::tempdir().unwrap();
    let css_path = temp.path().join("assets/ui/theme.css");
    std::fs::create_dir_all(css_path.parent().unwrap()).unwrap();
    let source = ".root {\n  color: white;\n  width: 320px;\n}\n";
    std::fs::write(&css_path, source).unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "css-asset",
        "theme.css",
        "acacia.uicore.cascadingstylesheets",
        "assets/ui/theme.css",
    )]);
    state.select_asset("css-asset");

    let snapshot = state.snapshot();
    let asset = selected_asset(&snapshot).expect("selected CSS asset");

    // A `.css` selection produces a preview context with `has_preview` true and
    // the file's text populated verbatim.
    assert!(
        asset_has_preview(asset),
        "a selected CSS asset must yield a preview"
    );
    let preview = css_source_preview(&snapshot, asset).expect("CSS asset has a source preview");
    assert_eq!(preview, source);
}

#[test]
fn non_css_assets_keep_their_preview_kind() {
    // An image asset keeps its image preview and produces no CSS source text.
    let image = AssetEntry::new("tex", "hero.png", "acacia.image.texture", "art/hero.png");
    assert!(
        asset_has_preview(&image),
        "an image asset keeps its existing image preview"
    );

    // A kindless, previewless asset stays previewless; neither gains a source
    // text preview from the CSS path.
    let other = AssetEntry::new("readme", "readme.txt", "", "notes/readme.txt");
    assert!(
        !asset_has_preview(&other),
        "a kindless asset with no preview stays previewless"
    );

    // `css_source_preview` never invents text for a non-CSS asset (no file read
    // needed: the kind/extension gate rejects both up front).
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![image.clone(), other.clone()]);
    let snapshot = state.snapshot();
    assert!(css_source_preview(&snapshot, &image).is_none());
    assert!(css_source_preview(&snapshot, &other).is_none());
}
