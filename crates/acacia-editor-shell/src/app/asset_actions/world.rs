use acacia_editor::session::{EditorCommandResult, EditorRefreshHint};
use acacia_editor::state::{AssetEntry, ConsoleEntry};
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::console::push_console_entry_synced;
use super::super::ActionContext;

/// Marker prefix carried in an asset drag's plain-text payload. Slint 1.17
/// made drag payloads opaque `data-transfer` values built and read session-side;
/// this prefix replaces the pre-1.17 `application/x-acacia-asset` mime-type
/// check with the same single constant marker.
const ASSET_DRAG_MARKER: &str = "application/x-acacia-asset:";

/// Build the `data-transfer` payload for an Assets-panel drag: the marker
/// prefix plus the asset id, carried as plain text.
pub(in crate::app) fn asset_drag_payload(asset_id: &str) -> slint::DataTransfer {
    slint::DataTransfer::from(slint::SharedString::from(format!(
        "{ASSET_DRAG_MARKER}{asset_id}"
    )))
}

/// Extract the asset id from a hovering or dropped `data-transfer`, or ""
/// when the transfer is not an acacia asset drag (e.g. a dock-tab panel drag
/// or a payload from outside the editor).
pub(in crate::app) fn asset_drag_id(data: &slint::DataTransfer) -> slint::SharedString {
    data.plain_text()
        .ok()
        .and_then(|text| {
            text.strip_prefix(ASSET_DRAG_MARKER)
                .map(slint::SharedString::from)
        })
        .unwrap_or_default()
}

/// The world action a dropped asset resolves to, derived purely from the project
/// asset entries so the three-way dispatch is unit-testable without a live
/// window. Missing-asset and `Script` handling stay in the drop callers: a script
/// drop needs the compiled behavior table and only applies to hierarchy drops,
/// and a vanished asset keeps its own "no longer in the project" warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WorldAssetDrop {
    /// Instantiate a node asset at this path. For a `Node` asset it is the asset's
    /// own path; for a model whose importer emitted a `<source>#node.acacia`
    /// sibling (the default after import) it is that fragment path, which the
    /// resolver reads from the import cache.
    InstantiateNode(String),
    /// A `Mesh`/`Model` asset with no `node.acacia` sibling (importer ran with
    /// generate_node=false, or a bare mesh asset): build a MeshFilter3D +
    /// MeshRenderer3D node referencing the dropped asset's own id. `base_name` is
    /// the asset's display name, auto-uniquified when the node is created.
    MeshNode { asset_id: String, base_name: String },
    /// The dropped asset is not droppable into the world. The caller emits its
    /// existing warning.
    Unsupported,
}

/// Classify a hierarchy/viewport asset drop for the world from the project asset
/// entries. Locked decision 6: the unified importer classifier reports `"acacia.asset.model"`
/// for fbx/gltf/glb/obj, but a stale build-layer entry may still say `"acacia.mesh.mesh"`, so
/// both are accepted. A model normally carries a `<source>#node.acacia` sibling
/// (both FBX and glTF emit it by default) and is instantiated as that node file;
/// only when the sibling is absent does it fall back to a bare mesh node.
pub(super) fn classify_world_asset_drop(assets: &[AssetEntry], asset_id: &str) -> WorldAssetDrop {
    let Some(entry) = assets.iter().find(|asset| asset.id == asset_id) else {
        return WorldAssetDrop::Unsupported;
    };
    match entry.kind.as_str() {
        "acacia.node.nodeasset" => WorldAssetDrop::InstantiateNode(entry.path.clone()),
        "acacia.mesh.mesh" | "acacia.asset.model" => {
            let sibling = format!("{}#node.acacia", entry.path);
            if assets.iter().any(|asset| asset.path == sibling) {
                WorldAssetDrop::InstantiateNode(sibling)
            } else {
                WorldAssetDrop::MeshNode {
                    asset_id: entry.id.clone(),
                    base_name: entry.name.clone(),
                }
            }
        }
        _ => WorldAssetDrop::Unsupported,
    }
}

pub(super) fn wire_asset_world_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let panel = surface.global::<crate::WorldHierarchyContract>();
    let assets = surface.global::<crate::AssetsContract>();
    let viewport = surface.global::<crate::ViewportContract>();

    assets.on_asset_drag_payload(|asset_id| asset_drag_payload(asset_id.as_str()));
    bridge.on_asset_drag_id(|data| asset_drag_id(&data));

    assets.on_instantiate_node_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (asset_path, asset_kind, selected_node) = {
                let snapshot = context.session().borrow().snapshot();
                let (path, kind) = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == snapshot.selected_asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default();
                (path, kind, snapshot.selected_node_id)
            };
            if asset_path.is_empty() || asset_kind != "acacia.node.nodeasset" {
                return;
            }
            let parent = (!selected_node.is_empty()).then_some(selected_node);
            run_command(&context, &window, move |session| {
                match session.instantiate_node_asset(&asset_path, parent) {
                    Ok(new_node_id) => {
                        let mut result = EditorCommandResult::succeeded(
                            format!("Instantiated node asset {asset_path}."),
                            "world",
                            vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                        );
                        result.extend_refresh(session.select_node(&new_node_id).refresh_hints);
                        result
                    }
                    Err(result) => result,
                }
            });
        }
    });

    panel.on_drop_asset_onto_node({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset_id, target_node_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let target_node_id = target_node_id.to_string();
            let (asset_path, asset_kind, drop) = {
                let snapshot = context.session().borrow().snapshot();
                let (path, kind) = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| (asset.path.clone(), asset.kind.clone()))
                    .unwrap_or_default();
                let drop = classify_world_asset_drop(&snapshot.assets, &asset_id);
                (path, kind, drop)
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            if asset_kind == "acacia.asset.script" {
                if target_node_id.is_empty() {
                    push_console_entry_synced(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        ConsoleEntry::warn("Drop a script onto a node to attach it.", "world"),
                    );
                    return;
                }
                // Scripts have no compiled identity of their own until Build
                // Scripts runs; resolve the dropped asset's class name (its file
                // stem, matching the create-script naming convention) to the
                // compiled behavior's fully-qualified name the same way Add
                // Component's attach path expects.
                let full_name = {
                    let snapshot = context.session().borrow().snapshot();
                    let stem = std::path::Path::new(&asset_path)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or_default();
                    snapshot
                        .script_behaviors
                        .iter()
                        .find(|behavior| behavior.simple_name == stem)
                        .map(|behavior| behavior.full_name.clone())
                };
                let Some(full_name) = full_name else {
                    push_console_entry_synced(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        ConsoleEntry::warn(
                            "Script is not compiled yet; run Build Scripts to attach it.",
                            "world",
                        ),
                    );
                    return;
                };
                run_command(&context, &window, move |session| {
                    session.attach_script_to_node(&target_node_id, &full_name)
                });
                return;
            }
            match drop {
                WorldAssetDrop::InstantiateNode(node_path) => {
                    let parent = (!target_node_id.is_empty()).then_some(target_node_id);
                    run_command(&context, &window, move |session| {
                        match session.instantiate_node_asset(&node_path, parent) {
                            Ok(new_node_id) => {
                                let mut result = EditorCommandResult::succeeded(
                                    format!("Instantiated node asset {node_path}."),
                                    "world",
                                    vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                                );
                                result.extend_refresh(
                                    session.select_node(&new_node_id).refresh_hints,
                                );
                                result
                            }
                            Err(result) => result,
                        }
                    });
                }
                WorldAssetDrop::MeshNode {
                    asset_id: mesh_asset_id,
                    base_name,
                } => {
                    run_command(&context, &window, move |session| {
                        let (result, _) =
                            session.create_mesh_node_for_existing_asset(&base_name, &mesh_asset_id);
                        result
                    });
                }
                WorldAssetDrop::Unsupported => {
                    push_console_entry_synced(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        ConsoleEntry::warn(
                            "Only node or model assets can be dropped into the hierarchy.",
                            "world",
                        ),
                    );
                }
            }
        }
    });

    viewport.on_drop_asset_onto_viewport({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset_id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset_id.to_string();
            let (asset_path, drop) = {
                let snapshot = context.session().borrow().snapshot();
                let path = snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .map(|asset| asset.path.clone())
                    .unwrap_or_default();
                let drop = classify_world_asset_drop(&snapshot.assets, &asset_id);
                (path, drop)
            };
            if asset_path.is_empty() {
                push_console_entry_synced(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    ConsoleEntry::warn("Dropped asset is no longer in the project.", "world"),
                );
                return;
            }
            let position = context.render().viewport_drop_position(x, y);
            match drop {
                WorldAssetDrop::InstantiateNode(node_path) => {
                    run_command(&context, &window, move |session| {
                        match session.instantiate_node_asset_at(&node_path, None, position) {
                            Ok(new_node_id) => {
                                let mut result = EditorCommandResult::succeeded(
                                    format!("Instantiated node asset {node_path}."),
                                    "world",
                                    vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                                );
                                result.extend_refresh(
                                    session.select_node(&new_node_id).refresh_hints,
                                );
                                result
                            }
                            Err(result) => result,
                        }
                    });
                }
                WorldAssetDrop::MeshNode {
                    asset_id: mesh_asset_id,
                    base_name,
                } => {
                    run_command(&context, &window, move |session| {
                        let (result, _) = session.create_mesh_node_for_existing_asset_at(
                            &base_name,
                            &mesh_asset_id,
                            position,
                        );
                        result
                    });
                }
                WorldAssetDrop::Unsupported => {
                    push_console_entry_synced(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        ConsoleEntry::warn(
                            "Only node or model assets can be dropped into the viewport.",
                            "world",
                        ),
                    );
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "../../tests/app/asset_actions/world/mod.rs"]
mod tests;
