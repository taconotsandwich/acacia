use super::model::item;
use acacia_editor::{project_capabilities::EditorPackageCapabilities, state::EditorPanelSnapshot};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

pub fn menu(snapshot: &EditorPanelSnapshot, capabilities: EditorPackageCapabilities) -> WindowMenu {
    let editing = !snapshot.play_session_state.is_active();
    let project = !snapshot.project_path.is_empty();
    let mut create = vec![item(
        "asset:folder",
        "New Folder",
        project && editing,
        None,
        true,
    )];
    for (enabled, key, label) in [
        (capabilities.can_create_material, "material", "New Material"),
        (
            capabilities.can_create_shader_graph,
            "shader-graph",
            "New Shader Graph",
        ),
    ] {
        if enabled {
            create.push(item(&format!("asset:{key}"), label, editing, None, true));
        }
    }
    let mut data: Vec<_> = snapshot
        .data_asset_types
        .iter()
        .map(|name| item(&format!("asset:data:{name}"), name, editing, None, true))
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
        (capabilities.can_create_timeline, "timeline", "New Timeline"),
        (
            capabilities.can_create_ui_document,
            "ui-document",
            "New UI Document",
        ),
        (project, "script", "New Script"),
    ] {
        if enabled {
            create.push(item(&format!("asset:{key}"), label, editing, None, true));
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
                editing,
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
            item(
                "import-asset",
                "Import Asset…",
                project && editing,
                None,
                true,
            ),
            Entry::Separator,
            item("asset:refresh", "Refresh Database", project, None, true),
            item(
                "asset:reimport-stale",
                "Reimport Stale Assets",
                project && editing,
                None,
                true,
            ),
        ],
    )
}
