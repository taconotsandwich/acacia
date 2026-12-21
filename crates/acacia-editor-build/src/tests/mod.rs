use super::*;

fn assets(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

const PANEL: &str = "<!DOCTYPE html><html><head><link rel=\"stylesheet\" href=\"panel.css\"></head><body><div class=\"panel\">Panel</div></body></html>";

#[test]
fn documents_compile_and_icons_copy_under_their_package_path() {
    let root = assets(&[
        ("ui/panel.html", PANEL),
        ("ui/panel.css", ".panel { width: 10px; }"),
        ("ui/nested/empty.html", "<!DOCTYPE html><html><body></body></html>"),
        ("icons/tool.png", "png bytes"),
        ("ui/notes.txt", "not a document"),
    ]);
    let out = tempfile::tempdir().unwrap();

    let prepared = prepare_assets("fixture-package", root.path(), out.path()).unwrap();

    assert_eq!(prepared, ["icons/tool.png", "ui/nested/empty.html", "ui/panel.html"]);
    for path in ["ui/nested/empty.html", "ui/panel.html"] {
        let bytes = std::fs::read(out.path().join(path)).unwrap();
        acacia_ui_core::UINodeDocument::from_node_bytes(&bytes).unwrap();
    }
    assert_eq!(std::fs::read(out.path().join("icons/tool.png")).unwrap(), b"png bytes");
    assert!(!out.path().join("ui/notes.txt").exists());
    assert!(!out.path().join("ui/panel.css").exists());
}

#[test]
fn a_linked_stylesheet_is_replaced_by_its_rules() {
    let root = assets(&[("panel.css", ".panel { width: 10px; }")]);
    let inlined = inline_stylesheets(root.path(), "panel.html", PANEL).unwrap();
    assert!(!inlined.contains("<link"), "{inlined}");
    assert!(inlined.contains("<style>.panel { width: 10px; }</style>"), "{inlined}");
}

#[test]
fn stylesheets_outside_the_assets_and_bad_package_ids_are_refused() {
    let out = tempfile::tempdir().unwrap();
    for href in ["../shared.css", "project://assets/ui/editor.css", "/abs.css"] {
        let root = assets(&[("panel.html", &PANEL.replace("panel.css", href))]);
        let error = prepare_assets("fixture-package", root.path(), out.path()).unwrap_err();
        assert!(
            matches!(
                &error,
                PrepareAssetsError::InvalidStylesheetHref { document, href: got }
                    if document == "panel.html" && got == href
            ),
            "{href}: {error}"
        );
    }
    let missing = assets(&[("panel.html", PANEL)]);
    assert!(matches!(
        prepare_assets("fixture-package", missing.path(), out.path()),
        Err(PrepareAssetsError::IO { .. })
    ));
    let root = assets(&[]);
    for package in ["", "Fixture", "fixture/package"] {
        assert!(
            matches!(
                prepare_assets(package, root.path(), out.path()),
                Err(PrepareAssetsError::InvalidPackageId { package: ref got }) if got == package
            ),
            "{package}"
        );
    }
}

#[test]
fn package_base_styles_precede_document_styles_and_support_head_variants() {
    let with_head = with_package_base_styles(
        "<!-- <header> --><html><HEAD id=\"h\"><style>.a{}</style></HEAD><body></body></html>",
    );
    assert!(with_head.starts_with("<!-- <header> --><html><HEAD id=\"h\"><style>"));
    assert!(with_head.ends_with("</style><style>.a{}</style></HEAD><body></body></html>"));
    let base_idx = with_head.find(acacia_editor_theme::PACKAGE_BASE_CSS).unwrap();
    let local_idx = with_head.find(".a{}").unwrap();
    assert!(base_idx < local_idx);

    let without_head =
        with_package_base_styles("<!-- <htmlx> --><HTML\tlang=\"en\"><body><button>Ok</button></body></HTML>");
    assert!(without_head.starts_with("<!-- <htmlx> --><HTML\tlang=\"en\"><head><style>"));
    assert!(without_head.ends_with("</style></head><body><button>Ok</button></body></HTML>"));
    assert!(without_head.contains(acacia_editor_theme::PACKAGE_BASE_CSS));

    let fragment = with_package_base_styles("<div class=\"panel\"></div>");
    assert!(fragment.starts_with("<head><style>"));
    assert!(fragment.ends_with("</style></head><div class=\"panel\"></div>"));
}

#[test]
fn package_documents_can_reference_shared_theme_tokens() {
    let root = assets(&[(
        "ui/themed.html",
        "<!DOCTYPE html><html><head><style>.card { background-color: var(--bg-subpanel); }</style></head>\
         <body><div class=\"card\"><button>Apply</button></div></body></html>",
    )]);
    let out = tempfile::tempdir().unwrap();

    let prepared = prepare_assets("fixture-package", root.path(), out.path()).unwrap();
    assert_eq!(prepared, ["ui/themed.html"]);
    let bytes = std::fs::read(out.path().join("ui/themed.html")).unwrap();
    acacia_ui_core::UINodeDocument::from_node_bytes(&bytes).unwrap();
}

#[test]
fn prepared_package_document_inherits_shared_audio_picker_tokens() {
    let html = concat!(
        "<!DOCTYPE html><html><body>",
        "<template name=\"audio-doc-panel\">",
        "<option id=\"audio-doc-panel\" class=\"audio-doc-panel\"",
        " acacia-item-key=\"$key\" acacia-bind-text=\"$item.title\"></option>",
        "</template>",
        "<select id=\"audio-doc-panels\" acacia-items=\"audio-doc-panels\"",
        " acacia-item-template=\"audio-doc-panel\"></select>",
        "</body></html>"
    );
    let root = assets(&[("ui/audio.html", html)]);
    let out = tempfile::tempdir().unwrap();

    let prepared = prepare_assets("fixture-package", root.path(), out.path()).unwrap();
    assert_eq!(prepared, ["ui/audio.html"]);
    let bytes = std::fs::read(out.path().join("ui/audio.html")).unwrap();
    let (_asset, compiled) = acacia_ui_core::UINodeDocument::from_node_bytes(&bytes).unwrap();
    assert!(!compiled.parse_inline_stylesheets().is_empty());

    let styled = with_package_base_styles(html);
    assert!(styled.contains("#audio-doc-panels > menu"));
    let popup = acacia_editor_theme::POPUP_BG;
    let selection = acacia_editor_theme::SELECTION_BG;
    let popup_hex = format!("#{:02x}{:02x}{:02x}", popup.red, popup.green, popup.blue);
    let selection_hex = format!("#{:02x}{:02x}{:02x}", selection.red, selection.green, selection.blue);
    assert!(styled.contains(&popup_hex), "missing {popup_hex} in injected styles");
    assert!(
        styled.contains(&selection_hex),
        "missing {selection_hex} in injected styles"
    );
}
