
#[test]
fn color_merge_subsystem_is_split_from_inspector_root() {
    let root_src = include_str!("../../../../dock/sinks/inspector.rs");
    let rgba_src = include_str!("../../../../dock/sinks/inspector/rgba.rs");

    let module_declaration = format!("{}{}", "#[path = \"inspector/rgba.rs\"]\n", "mod rgba;");
    assert!(
        root_src.contains(&module_declaration),
        "inspector root must load the rgba merge subsystem through a focused module"
    );

    let reexport = format!("{}{}", "pub(super) use rgba::", "parse_swatch_color;");
    assert!(
        root_src.contains(&reexport),
        "inspector root must preserve the existing parse_swatch_color export"
    );

    for helper in [
        "color_channel_parts",
        "find_color_channel",
        "rgba_row",
        "parse_swatch_color",
        "rgba_swatch",
    ] {
        let signature = format!("{}{}", "fn ", helper);
        assert!(
            !root_src.contains(&signature),
            "inspector root must not own rgba helper `{helper}`"
        );
        assert!(
            rgba_src.contains(&signature),
            "rgba module must own helper `{helper}`"
        );
    }
}
