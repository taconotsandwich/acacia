use super::*;

#[test]
fn vendored_heroicons_have_visible_svg_paint_fallbacks() {
    let icons_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/icons");
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&icons_dir).expect("ui/icons must be readable") {
        let path = entry.expect("icon entry must be readable").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
            continue;
        }
        checked += 1;
        let source = std::fs::read_to_string(&path).expect("icon SVG must be readable");
        assert!(
                !source.contains("currentColor"),
                "{} must use explicit SVG paint so icons remain visible when Slint does not resolve CSS currentColor",
                path.display()
            );
        assert!(
            source.contains("fill=\"#ffffff\""),
            "{} must have a visible SVG fill fallback",
            path.display()
        );
        for line in source.lines().filter(|line| line.contains("<path")) {
            assert!(
                line.contains("fill=\"#ffffff\"") || line.contains("stroke=\"#ffffff\""),
                "{} has an unpainted SVG path: {line}",
                path.display()
            );
        }
    }
    assert!(checked > 0, "ui/icons must contain vendored Heroicon SVGs");

    let ui_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let icon_component =
        std::fs::read_to_string(ui_dir.join("icons.slint")).expect("icons.slint must be readable");
    let mut png_references = 0usize;
    for line in icon_component
        .lines()
        .filter(|line| line.contains("@image-url(\"icons"))
    {
        let marker = "@image-url(\"";
        let start = line.find(marker).expect("image-url marker must exist") + marker.len();
        let end = line[start..]
            .find('"')
            .expect("image-url path must be terminated")
            + start;
        let reference = &line[start..end];
        png_references += 1;
        assert!(
            reference.starts_with("icons-png/") && reference.ends_with(".png"),
            "Slint icon runtime references must use rasterized PNG Heroicons, got {reference}"
        );
        assert!(
            ui_dir.join(reference).exists(),
            "Slint icon runtime reference is missing: {reference}"
        );
        let png =
            std::fs::read(ui_dir.join(reference)).expect("Slint icon runtime PNG must be readable");
        assert!(
            png.len() > 26 && &png[0..8] == b"\x89PNG\r\n\x1a\n",
            "Slint icon runtime reference must be a PNG: {reference}"
        );
        assert_eq!(
            png[25], 6,
            "Slint icon runtime PNGs must be RGBA color type 6: {reference}"
        );
    }
    assert!(
        png_references > 0,
        "icons.slint must register rasterized Heroicon PNGs"
    );
    assert!(
        !icon_component.contains("colorize:"),
        "Heroicon PNGs must render directly; Image.colorize produced blank native-shell glyphs"
    );
    assert!(
            icon_component.contains("export component Icon inherits Rectangle"),
            "Icon must wrap Image in a Rectangle so caller-provided source is not clobbered by inherited Image state"
        );
    assert!(
        !icon_component.contains("export component Icon inherits Image"),
        "Icon must not inherit Image; that path produced blank native-shell glyphs"
    );
}

#[test]
fn managed_menu_entries_are_built_from_valid_command_declarations() {
    let declarations = ManagedEditorDeclarations {
        windows: Vec::<EditorWindowDeclaration>::new(),
        commands: vec![CommandDeclaration {
            id: "acacia.tests.command".to_string(),
            display_name: "Plugin Command".to_string(),
            category: "Tests".to_string(),
            description: "Runs a plugin command.".to_string(),
        }],
        menu_items: vec![
            MenuItemDeclaration {
                path: "Tests/Plugin Command".to_string(),
                command_id: "acacia.tests.command".to_string(),
                order: 20,
            },
            MenuItemDeclaration {
                path: "Tests/Missing".to_string(),
                command_id: "acacia.tests.missing".to_string(),
                order: 10,
            },
        ],
        shortcuts: Vec::<ShortcutDeclaration>::new(),
        node_creations: Vec::<NodeCreationDeclaration>::new(),
        tools: Vec::<EditorToolDeclaration>::new(),
        asset_actions: Vec::<AssetActionDeclaration>::new(),
        asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
        asset_importers: Vec::<AssetImporterDeclaration>::new(),
        asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
        overlays: Vec::<EditorOverlayDeclaration>::new(),
        inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
        build_processors: Vec::<ManagedTypeDeclaration>::new(),
        loaded_plugin_assemblies: Vec::new(),
    };

    let rows = managed_menu_entries(&declarations);

    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).expect("managed menu row");
    assert_eq!(row.title.as_str(), "Tests/Plugin Command");
    assert_eq!(row.command_id.as_str(), "acacia.tests.command");
}

#[test]
fn node_create_menu_entries_are_filtered_by_enabled_packages() {
    let declarations = ManagedEditorDeclarations {
        windows: Vec::<EditorWindowDeclaration>::new(),
        commands: Vec::<CommandDeclaration>::new(),
        menu_items: Vec::<MenuItemDeclaration>::new(),
        shortcuts: Vec::<ShortcutDeclaration>::new(),
        node_creations: vec![
            NodeCreationDeclaration {
                id: "acacia.create.general".to_string(),
                menu_path: "Create/General Node".to_string(),
                display_name: "General Node".to_string(),
                dimension: "general".to_string(),
                components: Vec::new(),
                icon_id: "square-3-stack-3d".to_string(),
                order: 0,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.node2d".to_string(),
                menu_path: "Create/Node2D".to_string(),
                display_name: "Node2D".to_string(),
                dimension: "2d".to_string(),
                components: Vec::new(),
                icon_id: "rectangle-group".to_string(),
                order: 5,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.node3d".to_string(),
                menu_path: "Create/Node3D".to_string(),
                display_name: "Node3D".to_string(),
                dimension: "3d".to_string(),
                components: Vec::new(),
                icon_id: "cube".to_string(),
                order: 6,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.camera2d".to_string(),
                menu_path: "Create/Camera2D".to_string(),
                display_name: "Camera2D".to_string(),
                dimension: "2d".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "Camera2D".to_string(),
                    display_name: "Camera2D".to_string(),
                }],
                icon_id: "camera".to_string(),
                order: 10,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.camera3d".to_string(),
                menu_path: "Create/Camera3D".to_string(),
                display_name: "Camera3D".to_string(),
                dimension: "3d".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "Camera3D".to_string(),
                    display_name: "Camera3D".to_string(),
                }],
                icon_id: "camera".to_string(),
                order: 20,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.panel".to_string(),
                menu_path: "Create/UI/Panel".to_string(),
                display_name: "Panel".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "rectangle-group".to_string(),
                order: 30,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.button".to_string(),
                menu_path: "Create/UI/Button".to_string(),
                display_name: "Button".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "rectangle-group".to_string(),
                order: 40,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.label".to_string(),
                menu_path: "Create/UI/Label".to_string(),
                display_name: "Label".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "document-text".to_string(),
                order: 50,
                placement: "none".to_string(),
            },
            NodeCreationDeclaration {
                id: "acacia.create.ui.image".to_string(),
                menu_path: "Create/UI/Image".to_string(),
                display_name: "Image".to_string(),
                dimension: "general".to_string(),
                components: vec![ComponentTypeDeclaration {
                    stable_id: "UICanvas".to_string(),
                    display_name: "UICanvas".to_string(),
                }],
                icon_id: "photo".to_string(),
                order: 60,
                placement: "none".to_string(),
            },
        ],
        tools: Vec::<EditorToolDeclaration>::new(),
        asset_actions: Vec::<AssetActionDeclaration>::new(),
        asset_preview_providers: Vec::<AssetPreviewProviderDeclaration>::new(),
        asset_importers: Vec::<AssetImporterDeclaration>::new(),
        asset_postprocessors: Vec::<ManagedTypeDeclaration>::new(),
        overlays: Vec::<EditorOverlayDeclaration>::new(),
        inspector_editors: Vec::<InspectorEditorDeclaration>::new(),
        build_processors: Vec::<ManagedTypeDeclaration>::new(),
        loaded_plugin_assemblies: Vec::new(),
    };
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-render2d", "acacia-ui"]).unwrap();
    let manifest = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages);

    let rows = node_create_menu_entries(&declarations, &manifest);
    let titles = (0..rows.row_count())
        .map(|index| rows.row_data(index).unwrap().title.to_string())
        .collect::<Vec<_>>();

    assert_eq!(
        titles,
        vec![
            "General Node",
            "Node2D",
            "Camera2D",
            "UI/Panel",
            "UI/Button",
            "UI/Label",
            "UI/Image"
        ]
    );
    assert!(!titles.iter().any(|title| title == "Node3D"));
    assert!(!titles.iter().any(|title| title == "Camera3D"));
}
