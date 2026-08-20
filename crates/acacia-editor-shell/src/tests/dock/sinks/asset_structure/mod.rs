
#[test]
fn asset_kind_builders_are_split_from_asset_structure_root() {
    let root_src = include_str!("../../../../dock/sinks/asset_structure.rs");
    let node_asset_src = include_str!("../../../../dock/sinks/asset_structure/node_asset.rs");
    let ui_document_src = include_str!("../../../../dock/sinks/asset_structure/ui_document.rs");
    let css_stylesheet_src =
        include_str!("../../../../dock/sinks/asset_structure/css_stylesheet.rs");

    for module in [
        ("asset_structure/node_asset.rs", "mod node_asset;"),
        ("asset_structure/ui_document.rs", "mod ui_document;"),
        ("asset_structure/css_stylesheet.rs", "mod css_stylesheet;"),
    ] {
        let declaration = format!("{}{}{}{}", "#[path = \"", module.0, "\"]\n", module.1);
        assert!(
            root_src.contains(&declaration),
            "asset structure root must load `{}` through a focused module",
            module.0
        );
    }

    for helper in [
        "set_node_asset_structure",
        "is_node_asset",
        "read_node_asset_nodes",
        "selected_node_asset_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "asset structure root must not own node asset helper `{helper}`"
        );
        assert!(
            node_asset_src.contains(&signature),
            "node asset module must own helper `{helper}`"
        );
    }

    for helper in [
        "set_ui_document_structure",
        "selected_ui_structure_row",
        "flatten_ui_structure",
        "ui_document_outline_matches",
        "ui_structure_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "asset structure root must not own ui document helper `{helper}`"
        );
        assert!(
            ui_document_src.contains(&signature),
            "ui document module must own helper `{helper}`"
        );
    }

    for helper in [
        "set_css_stylesheet_structure",
        "is_css_stylesheet_asset",
        "read_css_asset_source",
        "selected_css_structure_row",
        "css_structure_id_exists",
        "flatten_css_structure",
        "css_structure_row",
    ] {
        // `(` disambiguates `is_css_stylesheet_asset` from the parent's own
        // `is_css_stylesheet_asset_cfg`, which legitimately stays in this file.
        let signature = format!("{}{}{}", "fn ", helper, "(");
        assert!(
            !root_src.contains(&signature),
            "asset structure root must not own css stylesheet helper `{helper}`"
        );
        assert!(
            css_stylesheet_src.contains(&signature),
            "css stylesheet module must own helper `{helper}`"
        );
    }

    let dispatcher = format!("{}{}", "pub(super) fn ", "set_asset_structure(");
    assert!(
        root_src.contains(&dispatcher),
        "asset structure root must keep the set_asset_structure dispatcher"
    );
}
