use super::model::item;
use acacia_editor::{project_capabilities::EditorPackageCapabilities, state::EditorPanelSnapshot};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

/// Slint's Assets menu (`main.slint` 388-494) has no enable rule but the
/// data asset hint's.
pub fn menu(snapshot: &EditorPanelSnapshot, capabilities: EditorPackageCapabilities) -> WindowMenu {
    let mut create = vec![item("asset:folder", "New Folder", true, None, true)];
    if capabilities.can_create_material {
        create.push(item("asset:material", "New Material", true, None, true));
    }
    #[cfg(feature = "editor-package-acacia-graph")]
    {
        for template in &snapshot.graph_templates {
            create.push(item(
                &format!("asset:graph:{}", template.key),
                &format!("New {}", template.label),
                true,
                None,
                true,
            ));
        }
    }
    let mut data: Vec<_> = snapshot
        .data_asset_types
        .iter()
        .map(|name| item(&format!("asset:data:{name}"), name, true, None, true))
        .collect();
    if data.is_empty() {
        data.push(item(
            "no-data-types",
            "Run Build Scripts to add types",
            false,
            None,
            true,
        ));
    }
    create.push(Entry::Menu(WindowMenu::new(
        "menu-data-assets",
        "New Data Asset",
        data,
    )));
    for (enabled, key, label) in [
        (
            capabilities.can_create_animation_clip,
            "animation",
            "New Animation Clip",
        ),
        (
            capabilities.can_create_sprite_clip,
            "sprite-clip",
            "New Sprite Clip",
        ),
        (capabilities.can_create_timeline, "timeline", "New Timeline"),
        (capabilities.can_create_tween, "tween", "New Tween"),
        (
            capabilities.can_create_ui_document,
            "ui-document",
            "New UI Document",
        ),
        (true, "script", "New Script"),
    ] {
        if enabled {
            create.push(item(&format!("asset:{key}"), label, true, None, true));
        }
    }
    if capabilities.can_create_primitive_mesh {
        create.push(Entry::Separator);
        for (shape, label) in [
            ("cube", "New Cube"),
            ("sphere", "New Sphere"),
            ("plane", "New Plane"),
            ("capsule", "New Capsule"),
        ] {
            create.push(item(
                &format!("asset:primitive:{shape}"),
                label,
                true,
                None,
                true,
            ));
        }
    }
    WindowMenu::new(
        "menu-assets",
        "Assets",
        vec![
            Entry::Menu(WindowMenu::new("menu-asset-create", "Create", create)),
            item("import-asset", "Import Asset…", true, None, true),
            Entry::Separator,
            item("asset:refresh", "Refresh Database", true, None, true),
            item(
                "asset:reimport-stale",
                "Reimport Stale Assets",
                true,
                None,
                true,
            ),
        ],
    )
}
