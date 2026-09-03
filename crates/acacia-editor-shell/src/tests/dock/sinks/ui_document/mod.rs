mod authoring;
mod style_facts;
mod style_rows;

#[test]
fn ui_document_sink_rows_are_split_by_concern() {
    let root_src = include_str!("../../../../dock/sinks/ui_document.rs");
    let authoring_src = include_str!("../../../../dock/sinks/ui_document/authoring.rs");
    let outline_src = include_str!("../../../../dock/sinks/ui_document/outline.rs");
    let linked_stylesheet_src =
        include_str!("../../../../dock/sinks/ui_document/linked_stylesheet.rs");
    let style_facts_src = include_str!("../../../../dock/sinks/ui_document/style_facts.rs");
    let style_rows_src = include_str!("../../../../dock/sinks/ui_document/style_rows.rs");

    for module in [
        ("ui_document/authoring.rs", "mod authoring;"),
        ("ui_document/outline.rs", "mod outline;"),
        ("ui_document/linked_stylesheet.rs", "mod linked_stylesheet;"),
        ("ui_document/style_facts.rs", "mod style_facts;"),
        ("ui_document/style_rows.rs", "mod style_rows;"),
    ] {
        let declaration = format!("{}{}{}{}", "#[path = \"", module.0, "\"]\n", module.1);
        assert!(
            root_src.contains(&declaration),
            "ui document root must load `{}` through a focused module",
            module.0
        );
    }

    for helper in [
        "ui_document_target_asset",
        "is_ui_document_asset",
        "ui_document_source_path",
        "read_ui_document_outline",
        "read_ui_document_source",
        "selected_ui_element",
        "ui_document_header_row",
        "ui_document_element_row",
        "ui_document_element_detail_rows",
        "ui_document_detail_row",
        "ui_document_error_row",
        "ui_document_prepare_authoring_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "ui document root must not own outline helper `{helper}`"
        );
        assert!(
            outline_src.contains(&signature),
            "outline module must own helper `{helper}`"
        );
    }

    for helper in [
        "ui_document_stylesheet_rows",
        "read_linked_stylesheet",
        "resolve_linked_stylesheet_file",
        "ui_stylesheet_header_row",
        "ui_stylesheet_field_row",
        "ui_stylesheet_note_row",
        "ui_stylesheet_error_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "ui document root must not own linked stylesheet helper `{helper}`"
        );
        assert!(
            linked_stylesheet_src.contains(&signature),
            "linked stylesheet module must own helper `{helper}`"
        );
    }

    for helper in [
        "ui_document_style_sources",
        "ui_document_style_property_rows",
        "ui_style_section_row",
        "ui_style_property_row",
        "ui_style_note_row",
        "ui_style_error_row",
        "ui_style_source_label",
        "css_swatch_color",
        "css_hex_swatch_color",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "ui document root must not own style row helper `{helper}`"
        );
        assert!(
            style_rows_src.contains(&signature),
            "style rows module must own helper `{helper}`"
        );
    }

    for helper in [
        "ui_document_authoring_rows",
        "ui_component_parameter_row",
        "ui_component_slot_row",
        "ui_element_binding_row",
        "ui_authoring_section_row",
        "ui_authoring_note_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "ui document root must not own authoring row helper `{helper}`"
        );
        assert!(
            authoring_src.contains(&signature),
            "authoring module must own helper `{helper}`"
        );
    }

    for helper in [
        "ui_document_style_fact_rows",
        "ui_style_fact_section_row",
        "ui_style_fact_row",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "ui document root must not own style fact helper `{helper}`"
        );
        assert!(
            style_facts_src.contains(&signature),
            "style facts module must own helper `{helper}`"
        );
    }

    let entrypoint = format!("{}{}(", "pub(super) fn ", "ui_document_inspector_rows");
    assert!(
        root_src.contains(&entrypoint),
        "ui document root must keep the inspector rows entrypoint"
    );
}
