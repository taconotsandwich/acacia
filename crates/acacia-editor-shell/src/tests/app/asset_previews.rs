use super::*;

#[test]
fn asset_preview_context_has_real_preview_paths() {
    let app_src = include_str!("../../app.rs");
    let app_state_src = include_str!("../../app/app_state.rs");
    let application_src = include_str!("../../app/application.rs");
    let render_coordinator_src = include_str!("../../app/render_coordinator.rs");
    let render_timer_src = include_str!("../../app/render_timer.rs");
    let preview_src = [
        include_str!("../../app/viewport_preview.rs"),
        include_str!("../../../../acacia-editor-host/src/viewport_preview_key.rs"),
        include_str!("../../app/viewport_preview/worlds.rs"),
    ]
    .concat();
    let viewport_startup_src = include_str!("../../app/viewport_startup.rs");
    let viewport_surfaces_src = include_str!("../../app/viewport_surfaces.rs");
    let shell_src = format!(
        "{app_src}\n{app_state_src}\n{application_src}\n{render_coordinator_src}\n{render_timer_src}\n{preview_src}\n{viewport_startup_src}\n{viewport_surfaces_src}"
    );
    let sinks_src = include_str!("../../dock/sinks.rs");
    for token in [
        "enum ViewportPreviewKey",
        "fn sync_authoring_viewport_preview",
        "fn sync_asset_preview",
        "asset_preview_renderer",
        "asset_preview_requests",
        "fn sync_asset_preview_frame_surfaces",
        "fn asset_preview_target_asset",
        "fn asset_preview_world",
        "fn node_asset_preview_world",
        "fn ui_document_preview_surface_world",
        "fn ui_document_preview_world",
        "UiDocumentPreviewMode",
        "preview_mode",
    ] {
        assert!(
            shell_src.contains(token),
            "shell app source must keep `{token}` for isolated Node/UI Viewport rendering"
        );
    }
    assert!(
        !sinks_src.contains("preview is not implemented"),
        "Asset Preview context copy must not advertise an unimplemented Asset Structure preview"
    );
    assert!(
            shell_src.contains("get_asset_structure_selected_asset_id")
                && shell_src.contains("selected_asset_preview_asset(snapshot)")
                && !shell_src.contains(&["get_ui", "_hierarchy_selected_asset_id"].concat()),
            "Asset Preview must route through selected asset structure state, not old UI hierarchy state"
        );
}

/// Every panel the editor registry knows must reach a real Slint component. The
/// dispatch clauses are checked against the registry itself, so a panel added to
/// `acacia_editor::panels` cannot silently fall through to the empty placeholder
/// body. Slint cannot instantiate a component by name, so those clauses stay --
/// but membership does not live here twice: the placeholder must key on the
/// `panel-known` flag the dock model derives from the same registry, never on a
/// hand-maintained list of id negations that a new panel would be missing from.
#[test]
fn panel_body_fallback_excludes_every_known_panel() {
    let region_src = super::dock_region_ui_source();
    for descriptor in acacia_editor::panels::PANELS {
        let id = descriptor.id;
        let component = format!("{}Panel", pascal_case(id));
        assert!(
            region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
            "PanelBody must dispatch `{id}` to `{component}`"
        );
    }
    assert!(
        region_src.contains("if !panel-known: Rectangle"),
        "PanelBody's placeholder body must key on the registry-derived `panel-known` flag"
    );
    assert!(
        !region_src.contains("panel-id != "),
        "PanelBody must not restate panel membership as id negations; `panel-known` carries it"
    );
}

/// `asset-preview` -> `AssetPreview`: the naming rule every panel component in
/// `panel_body.slint` follows.
fn pascal_case(id: &str) -> String {
    id.split('-')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().chain(characters).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}

/// `LogPanel` (toolbar, list, and detail pane together) is a single component
/// that `PanelBody` dispatches identically for a docked leaf and a torn-off
/// `FloatingPanelWindow` (both instantiate `PanelBody`, never a separate
/// stripped-down floating variant). A floated Log window dropping its
/// filters/command input (finding N2) would require a second, divergent Log
/// surface; this guards against one ever being introduced.
#[test]
fn floating_and_docked_log_panel_share_one_component() {
    let region_src = super::dock_region_ui_source();
    assert_eq!(
        region_src.matches("component LogPanel").count()
            + region_src.matches("import { LogPanel }").count(),
        1,
        "region.slint must import exactly one LogPanel component, not a docked/floating pair"
    );
    assert_eq!(
        region_src.matches("PanelBody {").count(),
        2,
        "exactly one docked-leaf PanelBody and one FloatingPanelWindow PanelBody \
             instantiation are expected; a divergent floating panel body would show \
             up as a third site"
    );
}

/// INVARIANT (finding N13): `FloatingPanelWindow` must be resizable, mirroring
/// `MainWindow`. A fixed `width:`/`height:` binding pins min == max, which makes
/// the winit backend report the window as non-resizable and drops the native
/// maximize control -- `preferred-width`/`preferred-height` (leaving min != max)
/// plus a `min-width`/`min-height` floor keeps the window able to grow.
#[test]
fn floating_panel_window_is_resizable() {
    let region_src = super::dock_region_ui_source();
    let start = region_src
        .find("export component FloatingPanelWindow")
        .expect("FloatingPanelWindow must exist");
    let end = region_src[start..]
        .find("\n\n")
        .map(|n| start + n)
        .unwrap_or(region_src.len());
    let header = &region_src[start..end];

    assert!(
        header.contains("preferred-width:") && header.contains("preferred-height:"),
        "the window root must set preferred-width/preferred-height, not a fixed size"
    );
    assert!(
        header.contains("min-width:") && header.contains("min-height:"),
        "the window root must set a min-width/min-height floor"
    );
    assert!(
        !header.contains("\n    width:") && !header.contains("\n    height:"),
        "the window root must not ALSO bind a fixed width:/height: (that would re-pin \
         min == max)"
    );
    assert!(
        !header.contains("max-width:") && !header.contains("max-height:"),
        "the window root must not cap max-width/max-height (that re-pins min == max and \
         makes it non-resizable again)"
    );
}

#[test]
fn ui_document_asset_preview_is_ui_package_gated() {
    let preview_src = [
        include_str!("../../app/viewport_preview.rs"),
        include_str!("../../../../acacia-editor-host/src/viewport_preview_key.rs"),
        include_str!("../../app/viewport_preview/worlds.rs"),
    ]
    .concat();
    let preview_input_src = include_str!("../../app/asset_preview_input.rs");
    let app_src = include_str!("../../app.rs");

    for token in [
        "#[cfg(feature = \"editor-package-acacia-ui\")]\npub(super) fn is_ui_document_preview_asset",
        "#[cfg(not(feature = \"editor-package-acacia-ui\"))]\npub(super) fn is_ui_document_preview_asset",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\nfn ui_document_preview_surface_world",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\n#[cfg_attr(not(test), allow(dead_code))]\npub(in crate::app) fn ui_document_preview_world",
        "#[cfg(feature = \"editor-package-acacia-ui\")]\n    UiDocument",
    ] {
        assert!(
            preview_src.contains(token),
            "viewport preview source must keep UI preview token `{token}` package-gated"
        );
    }
    assert!(
        app_src
            .contains("#[cfg(all(\n    feature = \"editor-package-acacia-ui\",\n    feature = \"editor-package-acacia-rendering3d\"\n))]\nmod asset_preview_input;"),
        "asset preview input must compile only with the UI and rendering3d editor packages"
    );
    let action_registry_src = include_str!("../../app/action_registry.rs");
    assert!(
        action_registry_src.contains(
            "#[cfg(all(\n    feature = \"editor-package-acacia-ui\",\n    feature = \"editor-package-acacia-rendering3d\"\n))]\nuse super::asset_preview_input::wire_asset_preview_input;"
        ) && action_registry_src.contains(
            "#[cfg(all(\n        feature = \"editor-package-acacia-ui\",\n        feature = \"editor-package-acacia-rendering3d\"\n    ))]\n    wire_asset_preview_input(surface, actions);"
        ),
        "both the asset preview input import and its registry wiring must require UI and rendering3d"
    );
    assert!(
        preview_input_src.contains("use super::action_context::ActionContext;")
            && preview_input_src.contains("fn wire_asset_preview_input("),
        "UI preview input must own its action callback boundary"
    );
    assert!(
        !preview_src.contains("ActionContext")
            && !preview_src.contains("fn wire_asset_preview_input("),
        "viewport preview data construction must remain independent of action wiring"
    );
    assert!(
        app_src.contains("#[cfg(all(test, feature = \"editor-package-acacia-ui\"))]\nuse self::viewport_preview::ui_document_preview_world;"),
        "app tests must not import UIDocument preview builders without the UI package"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn ui_document_preview_world_wraps_asset_in_explicit_screen_overlay_canvas() {
    let asset = AssetEntry::new(
        "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
        "HUD",
        "acacia.uicore.compileduidocument",
        "ui/hud.html",
    );
    let world = ui_document_preview_world(&asset, UiDocumentPreviewMode::Overlay)
        .expect("valid preview world");
    assert_eq!(world.header.format_version, 1);
    assert_eq!(world.nodes.len(), 1);

    let node = &world.nodes[0];
    assert_eq!(node.dimension.as_deref(), Some("general"));
    assert!(node.transform_2d.is_none());
    assert!(node.transform_3d.is_none());

    let canvas = node
        .components
        .get("UICanvas")
        .and_then(acacia_binary::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas
            .get("Document")
            .and_then(acacia_binary::Value::as_str),
        Some("e7ac48ca-a834-4c11-90e1-73cb2af7bc94")
    );
    assert_eq!(
        canvas
            .get("RenderMode")
            .and_then(acacia_binary::Value::as_str),
        Some("ScreenSpaceOverlay")
    );
    assert_eq!(
        canvas
            .get("ScaleMode")
            .and_then(acacia_binary::Value::as_str),
        Some("ScaleWithScreenSize")
    );
    assert_eq!(
        canvas
            .get("TargetWindow")
            .and_then(acacia_binary::Value::as_integer),
        Some(0)
    );
    assert_eq!(
        canvas
            .get("ReferenceResolution")
            .and_then(acacia_binary::Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        canvas
            .get("ScreenMatchMode")
            .and_then(acacia_binary::Value::as_str),
        Some("MatchWidthOrHeight")
    );
    assert_eq!(
        canvas
            .get("MatchWidthOrHeight")
            .and_then(acacia_binary::Value::as_float),
        Some(0.5)
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn ui_document_preview_world_builds_camera_and_world_modes_with_required_refs() {
    let asset = AssetEntry::new(
        "e7ac48ca-a834-4c11-90e1-73cb2af7bc94",
        "HUD",
        "acacia.uicore.compileduidocument",
        "ui/hud.html",
    );

    let camera_world = ui_document_preview_world(&asset, UiDocumentPreviewMode::Camera2D).unwrap();
    assert_eq!(camera_world.nodes.len(), 2);
    let camera = camera_world
        .nodes
        .iter()
        .find(|node| node.name == "UIPreviewCamera2D".into())
        .expect("synthetic camera node");
    assert_eq!(camera.dimension.as_deref(), Some("2d"));
    assert!(camera.components.contains_key("Camera2D"));
    let canvas = camera_world
        .nodes
        .iter()
        .find(|node| node.name == "UICanvasPreview".into())
        .expect("canvas node");
    let canvas_table = canvas
        .components
        .get("UICanvas")
        .and_then(acacia_binary::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas_table
            .get("RenderMode")
            .and_then(acacia_binary::Value::as_str),
        Some("ScreenSpaceCamera")
    );
    assert_eq!(
        canvas_table
            .get("TargetCamera")
            .and_then(acacia_binary::Value::as_str),
        Some(camera.id.to_string().as_str())
    );

    let world_space = ui_document_preview_world(&asset, UiDocumentPreviewMode::World2D).unwrap();
    assert_eq!(world_space.nodes.len(), 3);
    assert!(
        world_space.nodes.iter().any(|node| {
            node.name == "UIPreviewCamera2D".into() && node.components.contains_key("Camera2D")
        }),
        "world-space asset preview should include a synthetic Camera2D view"
    );
    let placement = world_space
        .nodes
        .iter()
        .find(|node| node.name == "UIPreviewPlacement2D".into())
        .expect("synthetic placement node");
    assert_eq!(placement.dimension.as_deref(), Some("2d"));
    let canvas = world_space
        .nodes
        .iter()
        .find(|node| node.name == "UICanvasPreview".into())
        .expect("canvas node");
    let canvas_table = canvas
        .components
        .get("UICanvas")
        .and_then(acacia_binary::Value::as_table)
        .expect("UICanvas component");
    assert_eq!(
        canvas_table
            .get("RenderMode")
            .and_then(acacia_binary::Value::as_str),
        Some("WorldSpace")
    );
    assert_eq!(
        canvas_table
            .get("WorldPlacement")
            .and_then(acacia_binary::Value::as_str),
        Some(placement.id.to_string().as_str())
    );
}

#[test]
fn ui_document_selection_preserves_asset_preview_content_and_transform() {
    let asset_preview_src = include_str!("../../../ui/panels/asset_preview.slint");
    let viewport_preview_src = include_str!("../../app/viewport_preview.rs");

    let preview_key_line = asset_preview_src
        .lines()
        .find(|line| line.contains("property <string> preview-key:"))
        .expect("Asset Preview must declare its transform-reset content key");
    assert!(preview_key_line.contains("EditorBridge.selected-asset-path"));
    assert!(preview_key_line.contains("AssetPreviewContract.asset-preview-label"));
    assert!(
        !preview_key_line.contains("asset-structure-selected-id"),
        "element selection must not reset Asset Preview zoom/pan"
    );

    let sync_start = viewport_preview_src
        .find("pub(super) fn sync_asset_preview(")
        .expect("asset preview sync must exist");
    let sync_end = viewport_preview_src[sync_start..]
        .find("pub(super) fn asset_preview_uses_runtime_surface")
        .expect("asset preview sync should end before runtime-surface helpers")
        + sync_start;
    let sync = &viewport_preview_src[sync_start..sync_end];
    let highlight_pos = sync
        .find("renderer.set_ui_selection_highlight(preview.ui_selection.clone());")
        .expect("element selection must update the live preview highlight");
    let cache_hit_pos = sync
        .find("preview_content_matches(active_key.as_ref(), &preview.key)")
        .expect("asset preview sync must retain its content cache guard");
    assert!(
        highlight_pos < cache_hit_pos,
        "selection highlight must update before an unchanged content key skips reload"
    );
}
