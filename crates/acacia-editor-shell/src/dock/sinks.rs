//! Snapshot-to-Slint sink layer.
//!
//! Converts the editor's read-only [`EditorPanelSnapshot`] into the row structs
//! generated from `ui/` and pushes them into the [`EditorBridge`] global, from
//! which every panel — wherever it is docked — reads its data. [`sync_all`]
//! refreshes everything; [`sync_hints`] refreshes only the groups a command
//! touched, mapping each [`EditorRefreshHint`] to its setters.
//!
//! Sinks only read the snapshot and write bridge properties. They never borrow
//! the editor host or mutate the dock tree, so they are reentrancy-safe against
//! the `run_command` / dock-mutation borrow patterns in `main.rs`.

use std::collections::HashSet;
use std::rc::Rc;

use acacia_api_desc::{ComponentCategory, ComponentDescriptor};
use acacia_editor::asset_tree::{self, FolderNode};
use acacia_editor::service::{EditorJobSnapshot, EditorJobStatus, EditorRefreshHint};
use acacia_editor::state::{
    AssetEntry, AssetLifecycleState, ConsoleEntry, ConsoleLevel, EditorPanelSnapshot,
    InspectorField, InspectorSection, SceneNode, ScriptBehaviorEntry, SectionKind,
};
use acacia_profiler::{FrameDetail, FrameSummary, ProfilerSnapshot};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::dock::bind::replace_model_rows;
use crate::thumbnails::{is_image_path, ThumbnailCache};
use crate::{
    AssetRow, ComponentOptionRow, ConsoleRow, EditorBridge, FloatingPanelWindow, FolderRow,
    FrameSummaryRow, GpuPassRow, HierarchyRow, InspectorRow, MainWindow, PhaseRow,
    ReferenceOptionRow, SpanRow, SystemRow, TaskRow,
};

const EDITOR_METADATA_COMPONENT: &str = "__editor";

pub trait BridgeSurface: ComponentHandle {
    fn editor_bridge(&self) -> EditorBridge<'_>;
}

impl BridgeSurface for MainWindow {
    fn editor_bridge(&self) -> EditorBridge<'_> {
        self.global::<EditorBridge>()
    }
}

impl BridgeSurface for FloatingPanelWindow {
    fn editor_bridge(&self) -> EditorBridge<'_> {
        self.global::<EditorBridge>()
    }
}

/// Build every panel model and scalar property from the snapshot. Called at
/// startup and after any command whose effects are broad. The `thumbs` cache is
/// consulted while building the asset grid; it lives on the UI thread because it
/// holds non-`Send` `slint::Image`s.
pub fn sync_all(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    thumbs: &ThumbnailCache,
) {
    let bridge = window.editor_bridge();
    set_hierarchy(&bridge, snapshot);
    set_inspector(&bridge, snapshot);
    set_folders(&bridge, snapshot);
    set_asset_child_folders(&bridge, snapshot);
    set_assets(&bridge, snapshot, thumbs);
    set_asset_browser_folder(&bridge, snapshot);
    set_console(&bridge, snapshot);
    set_tasks(&bridge, snapshot);
    set_project(&bridge, snapshot);
    set_history(&bridge, snapshot);
    set_viewport_status(&bridge, snapshot);
    set_selection(&bridge, snapshot);
    set_asset_selection(&bridge, snapshot);
}

/// Refresh only the panel groups implied by `hints`, reusing the same setters as
/// [`sync_all`]. Called after a command dispatches.
pub fn sync_hints(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
    thumbs: &ThumbnailCache,
) {
    let bridge = window.editor_bridge();
    for hint in hints {
        match hint {
            EditorRefreshHint::World => {
                set_hierarchy(&bridge, snapshot);
                set_history(&bridge, snapshot);
                set_viewport_status(&bridge, snapshot);
                set_selection(&bridge, snapshot);
            }
            EditorRefreshHint::History => {
                set_hierarchy(&bridge, snapshot);
                set_history(&bridge, snapshot);
                set_selection(&bridge, snapshot);
            }
            EditorRefreshHint::Inspector => {
                set_inspector(&bridge, snapshot);
                set_viewport_status(&bridge, snapshot);
                set_selection(&bridge, snapshot);
            }
            EditorRefreshHint::Assets => {
                set_inspector(&bridge, snapshot);
                set_folders(&bridge, snapshot);
                set_asset_child_folders(&bridge, snapshot);
                set_assets(&bridge, snapshot, thumbs);
                set_asset_browser_folder(&bridge, snapshot);
                set_asset_selection(&bridge, snapshot);
                // A script build refreshes the asset registry under an Assets hint;
                // re-sync the data-asset type list so freshly harvested types reach
                // the "New Data Asset" menu.
                set_data_asset_types(&bridge, snapshot);
            }
            EditorRefreshHint::Console => {
                set_console(&bridge, snapshot);
            }
            EditorRefreshHint::Project => {
                set_project(&bridge, snapshot);
                set_history(&bridge, snapshot);
            }
            EditorRefreshHint::Jobs => {
                set_tasks(&bridge, snapshot);
            }
        }
    }
}

fn set_hierarchy(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    // The hierarchy view-state lives on the bridge (so it survives every command
    // refresh); read it back here when rebuilding the rows.
    let collapsed = id_set(&bridge.get_hierarchy_collapsed());
    let selected_ids = id_set(&bridge.get_hierarchy_selected_ids());
    let filter = bridge.get_hierarchy_filter();
    let rows = flatten_hierarchy(
        &snapshot.scene_nodes,
        &snapshot.selected_node_id,
        &collapsed,
        &selected_ids,
        filter.as_str(),
    );
    bridge.set_hierarchy_rows(vec_model(rows));
}

/// Rebuild only the hierarchy rows from the bridge's current view-state. Used by
/// the view-state callbacks (expand/collapse, filter, selection-set edits) that
/// change nothing in the editor model but still need the rows recomputed.
pub fn sync_hierarchy(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let bridge = window.editor_bridge();
    set_hierarchy(&bridge, snapshot);
}

pub fn sync_inspector(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let bridge = window.editor_bridge();
    set_inspector(&bridge, snapshot);
}

/// Collect a Slint `[string]` model into a set of owned ids.
fn id_set(model: &ModelRc<SharedString>) -> HashSet<String> {
    model.iter().map(|value| value.to_string()).collect()
}

fn set_inspector(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    // Build the asset/node option models once per sync; every "asset"/"node"
    // row shares the same picker model via cheap ref-count clones.
    let options = InspectorOptions::from_snapshot(snapshot);
    // Flatten the section model into a single row list for the inspector: a
    // header pseudo-row per section, followed by its field rows unless the
    // section is collapsed.
    let mut rows = Vec::new();
    for section in snapshot
        .inspector_sections
        .iter()
        .filter(|section| snapshot.inspector_debug || !is_internal_node_section(section))
    {
        rows.extend(inspector_section_rows_for_mode(
            section,
            &options,
            snapshot.inspector_debug,
        ));
    }
    set_inspector_rows_preserving(bridge, rows);
    bridge.set_selected_node_id(SharedString::from(snapshot.selected_node_id.as_str()));
    bridge.set_selected_node_name(SharedString::from(snapshot.selected_node_name.as_str()));
    bridge.set_inspector_target_id(SharedString::from(snapshot.inspector_target_id.as_str()));
    bridge.set_inspector_selection_count(snapshot.inspector_selection_count as i32);
    bridge.set_inspector_locked(snapshot.inspector_locked);
    bridge.set_inspector_debug(snapshot.inspector_debug);
    set_inspector_target(bridge, snapshot);
    bridge.set_is_prefab_instance(snapshot.selected_is_prefab_instance);
    bridge.set_prefab_name(SharedString::from(
        snapshot.selected_prefab_path.as_deref().unwrap_or(""),
    ));
    bridge.set_component_options(vec_model(component_options(
        snapshot,
        bridge.get_component_filter().as_str(),
    )));
    bridge.set_component_picker_message(SharedString::from(component_picker_message(snapshot)));
    let collapsed = id_set(&bridge.get_reference_collapsed_folders());
    bridge.set_reference_options(vec_model(reference_options(
        snapshot,
        bridge.get_reference_kind().as_str(),
        bridge.get_reference_asset_kind().as_str(),
        bridge.get_reference_filter().as_str(),
        &collapsed,
    )));
}

/// Push the inspector rows while preserving the bridge's backing model handle.
///
/// The first sync against a bridge installs a persistent [`VecModel`]; every
/// later sync reuses that same model so a same-length refresh updates rows in
/// place (via [`replace_model_rows`]) instead of recreating the `ModelRc`. That
/// keeps the `ListView` delegates — and thus keyboard focus on the field being
/// edited — alive across the inspector refresh that follows each commit. The
/// model still rebuilds wholesale on a length change (selection change, fold
/// toggle, add/remove component), where dropping focus is expected.
///
/// Each bridge (the main window plus every floating panel window) owns its own
/// model, installed lazily on its first sync — so this needs no per-window
/// bookkeeping.
fn set_inspector_rows_preserving(bridge: &EditorBridge, rows: Vec<InspectorRow>) {
    let current = bridge.get_inspector_rows();
    if let Some(model) = current.as_any().downcast_ref::<VecModel<InspectorRow>>() {
        replace_model_rows(model, rows);
    } else {
        bridge.set_inspector_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
}

fn set_inspector_target(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    // The project-settings target carries an empty target id (the category lives
    // in each row's `field_key`), so it can't be resolved against a node/asset.
    // Drive the header from the target type directly: a fixed "Project Settings"
    // name, no kind/source/rename/enable affordances, and the project-settings
    // type so the inspector widgets route edits to `edit-project-setting`.
    if snapshot.inspector_target_type == "project-settings" {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from("Project Settings"));
        bridge.set_inspector_target_kind(SharedString::new());
        bridge.set_inspector_target_data_type(SharedString::new());
        bridge.set_inspector_target_icon(SharedString::new());
        bridge.set_inspector_target_source(SharedString::from("Project"));
        bridge.set_inspector_target_type(SharedString::from("project-settings"));
        bridge.set_inspector_target_component_count(0);
        bridge.set_inspector_target_script_count(0);
        bridge.set_inspector_can_rename(false);
        bridge.set_inspector_has_enabled_toggle(false);
        bridge.set_inspector_target_enabled(true);
        return;
    }

    if let Some(node) = snapshot
        .scene_nodes
        .iter()
        .find(|node| node.id == snapshot.inspector_target_id)
    {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from(node.name.as_str()));
        bridge.set_inspector_target_kind(SharedString::new());
        bridge.set_inspector_target_data_type(SharedString::new());
        bridge.set_inspector_target_icon(SharedString::new());
        bridge.set_inspector_target_source(SharedString::from("World Node"));
        bridge.set_inspector_target_type(SharedString::from("node"));
        bridge.set_inspector_target_component_count(
            node.components
                .keys()
                .filter(|key| key.as_str() != EDITOR_METADATA_COMPONENT)
                .count() as i32,
        );
        bridge.set_inspector_target_script_count(node.scripts.len() as i32);
        bridge.set_inspector_can_rename(true);
        bridge.set_inspector_has_enabled_toggle(true);
        bridge.set_inspector_target_enabled(node.active);
        return;
    }

    if let Some(asset) = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.inspector_target_id)
    {
        bridge.set_has_inspector_selection(true);
        bridge.set_inspector_target_name(SharedString::from(asset.name.as_str()));
        bridge.set_inspector_target_kind(SharedString::from(asset.kind.as_str()));
        bridge.set_inspector_target_data_type(SharedString::from(asset_data_type_label(asset)));
        bridge.set_inspector_target_icon(SharedString::from(asset_icon(asset)));
        bridge.set_inspector_target_source(SharedString::from("Asset"));
        bridge.set_inspector_target_type(SharedString::from("asset"));
        bridge.set_inspector_target_component_count(0);
        bridge.set_inspector_target_script_count(0);
        bridge.set_inspector_can_rename(false);
        bridge.set_inspector_has_enabled_toggle(false);
        bridge.set_inspector_target_enabled(true);
        return;
    }

    bridge.set_has_inspector_selection(false);
    bridge.set_inspector_target_id(SharedString::new());
    bridge.set_inspector_target_name(SharedString::new());
    bridge.set_inspector_target_kind(SharedString::new());
    bridge.set_inspector_target_data_type(SharedString::new());
    bridge.set_inspector_target_icon(SharedString::new());
    bridge.set_inspector_target_source(SharedString::new());
    bridge.set_inspector_target_type(SharedString::from("none"));
    bridge.set_inspector_target_component_count(0);
    bridge.set_inspector_target_script_count(0);
    bridge.set_inspector_can_rename(false);
    bridge.set_inspector_has_enabled_toggle(false);
    bridge.set_inspector_target_enabled(false);
}

fn component_options(snapshot: &EditorPanelSnapshot, filter: &str) -> Vec<ComponentOptionRow> {
    if snapshot.inspector_target_type != "node" {
        return Vec::new();
    }
    let Some(node) = snapshot
        .scene_nodes
        .iter()
        .find(|node| node.id == snapshot.inspector_target_id)
    else {
        return Vec::new();
    };

    let filter = filter.trim().to_lowercase();
    let mut rows = snapshot
        .component_descriptors
        .iter()
        .filter(|descriptor| {
            descriptor.classification.authoring
                && !descriptor.classification.hidden
                && !node.components.contains_key(&descriptor.name)
                && component_descriptor_matches(descriptor, &filter)
        })
        .map(|descriptor| ComponentOptionRow {
            name: SharedString::from(component_display_name(descriptor)),
            path: SharedString::from(format!(
                "{} / {}",
                component_category_label(&descriptor.category),
                component_option_path(descriptor)
            )),
            kind: SharedString::from("Component"),
            value: SharedString::from(descriptor.name.as_str()),
        })
        .collect::<Vec<_>>();

    let attached = node
        .scripts
        .keys()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    rows.extend(
        snapshot
            .script_behaviors
            .iter()
            .filter(|behavior| {
                !attached.contains(behavior.simple_name.as_str())
                    && !attached.contains(behavior.full_name.as_str())
                    && script_matches(behavior, &filter)
            })
            .map(|behavior| ComponentOptionRow {
                name: SharedString::from(behavior.simple_name.as_str()),
                path: SharedString::from(behavior.full_name.as_str()),
                kind: SharedString::from("Script"),
                value: SharedString::from(behavior.full_name.as_str()),
            }),
    );
    rows.sort_by(|a, b| {
        a.kind
            .as_str()
            .cmp(b.kind.as_str())
            .then_with(|| a.name.as_str().cmp(b.name.as_str()))
            .then_with(|| a.path.as_str().cmp(b.path.as_str()))
    });
    rows.dedup_by(|a, b| a.kind == b.kind && a.path == b.path);
    rows
}

/// Build the hierarchical option model for an asset/node reference picker.
///
/// `kind` selects the source list ("asset" -> assets, "node" -> scene nodes);
/// any other value yields just the "None" row. The list always leads with a
/// "None" leaf whose empty value clears the reference (the backend accepts
/// `""`).
///
/// For "asset", `asset_kind` is the expected asset descriptor key (e.g.
/// "Texture") and the candidate set is pre-filtered to assets of that kind
/// (with a safety fallback to every asset when the filter would hide all of
/// them — see [`filter_assets_by_kind`]). An empty `filter` renders a collapsible
/// folder tree (folders with no matching asset transitively are omitted; folders
/// in `collapsed` hide their contents); a non-empty `filter` flattens to the
/// matching asset leaves, each labeled with its containing folder.
///
/// `collapsed` is the set of folder paths the user has collapsed; empty means
/// every folder is expanded (the state on open).
///
/// For "node", the candidate set is the world node tree, rendered as a
/// depth-annotated tree (no folder/expansion machinery — nodes have no folders);
/// a non-empty `filter` flattens to matching node leaves.
fn reference_options(
    snapshot: &EditorPanelSnapshot,
    kind: &str,
    asset_kind: &str,
    filter: &str,
    collapsed: &HashSet<String>,
) -> Vec<ReferenceOptionRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = vec![reference_none_row()];
    match kind {
        "asset" => {
            let candidates = filter_assets_by_kind(&snapshot.assets, asset_kind);
            if filter.is_empty() {
                rows.extend(asset_folder_tree_rows(&candidates, collapsed));
            } else {
                rows.extend(
                    candidates
                        .iter()
                        .filter(|asset| {
                            reference_label_matches(&asset_object_label(asset), &filter)
                        })
                        .map(|asset| asset_leaf_row(asset, 0)),
                );
            }
        }
        "node" => rows.extend(node_tree_rows(&snapshot.scene_nodes, &filter)),
        _ => {}
    }
    rows
}

/// The leading "None" clear leaf shared by every picker kind.
fn reference_none_row() -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from("None"),
        value: SharedString::new(),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth: 0,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

/// Restrict `assets` to those whose kind matches the expected `asset_kind`
/// (via [`asset_kind_matches`]). An empty `asset_kind` (a bare AssetRef, a
/// material slot, or a script reference) keeps every asset. If the kind filter
/// would hide ALL assets — a mismatch between the descriptor's type name and the
/// project's registered kinds, which must not leave the picker empty — it falls
/// back to every asset so a stored reference can still be re-picked.
///
/// `AssetRef<AcaciaData>` (expected key normalizing to "acaciadata"/"data") is
/// the base data-asset reference: it accepts ANY data asset. Concrete game data
/// types register under their own type name (e.g. "WeaponStatsData"), which the
/// kind alias table cannot enumerate, so an entry carrying a harvested
/// `data_type_name` also matches — otherwise such assets would be invisible
/// until the never-empty fallback kicked in.
fn filter_assets_by_kind<'a>(assets: &'a [AssetEntry], asset_kind: &str) -> Vec<&'a AssetEntry> {
    let all = || assets.iter().collect::<Vec<_>>();
    if asset_kind.trim().is_empty() {
        return all();
    }
    let wants_any_data = matches!(
        asset_kind
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .as_str(),
        "acaciadata" | "data"
    );
    let filtered: Vec<&AssetEntry> = assets
        .iter()
        .filter(|asset| {
            asset_kind_matches(&asset.kind, asset_kind)
                || (wants_any_data && asset.data_type_name.is_some())
        })
        .collect();
    if filtered.is_empty() {
        all()
    } else {
        filtered
    }
}

/// Whether an asset's `kind` (the registry type name, or a path-inferred kind
/// like "Data"/"Node File") matches an expected descriptor type `key`.
///
/// The two vocabularies differ. The `expected` key is the C# class name of an
/// `AssetRef<T>`'s type argument, which the data-asset generator emits verbatim
/// (e.g. `TextureAsset`, `NodeAsset`, `AcaciaData`). The asset's `kind` is what
/// the import pipeline stamps as `type_name` (`Texture`, `Mesh`, `Material`,
/// `AudioClip`, `Sprite`, `TextureAtlas`, `AnimationClip2D`, `Node`, …) or, for
/// never-built files, a path-inferred kind (`Node File`, `Data`, …). Some C#
/// classes are named identically to their registry kind (`Sprite`,
/// `TextureAtlas`, `AnimationClip2D`/`AnimationClip3D`) and match directly; the
/// rest differ only by the `Asset` suffix or a "File" word.
///
/// Comparison is on a normalized form (lowercase, alphanumerics only) so
/// "Node File" normalizes to "nodefile". The alias table below pairs each
/// diverging C# class name (left) with the registry / path-inferred kind(s)
/// (right) it should match; matching is symmetric.
fn asset_kind_matches(asset_kind: &str, expected: &str) -> bool {
    fn normalize(value: &str) -> String {
        value
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    }
    let asset = normalize(asset_kind);
    let expected = normalize(expected);
    if asset == expected {
        return true;
    }
    // C# class name (`class`) <-> registry / path-inferred kind (`kind`).
    let aliased = |class: &str, kind: &str| {
        matches!(
            (class, kind),
            ("textureasset", "texture")
                | ("audioclipasset", "audioclip")
                | ("meshasset", "mesh")
                | ("materialasset", "material")
                | ("nodeasset", "node")
                | ("nodeasset", "nodefile")
                | ("acaciadata", "data")
        )
    };
    aliased(expected.as_str(), asset.as_str()) || aliased(asset.as_str(), expected.as_str())
}

/// Map an asset `kind` (the registry type name, or a path-inferred kind like
/// "Node File"/"Data") to a Heroicon token. The token names a vendored icon the
/// Slint `Icons.kind-icon` dispatch resolves to an image; classification lives
/// here so it is unit-tested without a window. Every unmatched kind — including
/// sub-asset kinds with no clean metaphor — falls back to the generic "document"
/// glyph rather than stretching an icon. Matched on a normalized form (lowercase,
/// alphanumerics only) so "Node File" hits the same arm as "NodeFile".
pub(crate) fn asset_kind_icon(kind: &str) -> &'static str {
    let normalized: String = kind
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        // Harvested AcaciaData / ScriptableObject-style data assets (registry
        // "Data", or a never-built game file inferred to "Data").
        "data" | "acaciadata" => "circle-stack",
        // 2D image-family assets: textures, sprites, atlases, raw images.
        "texture" | "sprite" | "image" | "textureatlas" => "photo",
        // 3D geometry.
        "mesh" | "model" => "cube",
        // Audio clips.
        "audio" | "audioclip" => "musical-note",
        // Animation clips (2D/3D); the graph asset stays generic (no clean glyph).
        "animationclip2d" | "animationclip3d" => "film",
        // Material assets (registry "Material" or path-inferred from .acacia-material).
        "material" => "swatch",
        // Node/scene files: a project's instantiable scene-graph documents.
        "nodefile" | "node" => "globe-alt",
        // C# scripts.
        "script" => "document-text",
        // Tile data: tilesets and per-tile map data.
        "tileset" | "tiledata" => "map",
        // UI documents.
        "uidocument" => "rectangle-group",
        // Everything else — text/binary assets, solutions, project files, sub-assets,
        // and any kind without a fitting Heroicon — uses the generic document glyph.
        _ => "document",
    }
}

/// Icon token for an asset row or inspector header. Data assets always read as
/// data: game data assets register under their concrete type name (e.g.
/// "WeaponStatsData"), which [`asset_kind_icon`] cannot enumerate, so the
/// presence of a harvested data type wins over the kind match.
pub(crate) fn asset_icon(asset: &AssetEntry) -> &'static str {
    if asset.data_type_name.is_some() {
        "circle-stack"
    } else {
        asset_kind_icon(&asset.kind)
    }
}

/// Display label for a data asset's concrete type, Unity's ScriptableObject
/// class line: "WeaponStatsData (Data)" when the registry kind IS the type name
/// (game data assets register under their concrete type), otherwise
/// "WeaponStatsData (Kind)". Empty for non-data assets, which show bare kind.
fn asset_data_type_label(asset: &AssetEntry) -> String {
    match asset.data_type_name.as_deref() {
        Some(type_name) if type_name == asset.kind => format!("{type_name} (Data)"),
        Some(type_name) => format!("{type_name} ({})", asset.kind),
        None => String::new(),
    }
}

/// Build the collapsible folder-tree rows for the asset picker from the
/// (already kind-filtered) candidate set. Reuses [`asset_tree::folder_tree`] for
/// the pre-order, depth-annotated folder layout, then under each expanded folder
/// emits a leaf row per top-level asset whose immediate parent is that folder.
///
/// Sub-asset candidates (entries whose path embeds an owning file as
/// `<file>#<subname>`, e.g. a SpriteRenderer2D Sprite slot listing the named
/// sprites packed in a `.png` sheet) have no folder of their own — their parent
/// is a file, not a directory — so they are grouped under a collapsible *file
/// branch* row nested in the file's real folder, with the sub-assets as leaves
/// beneath it (Unity's sub-asset disclosure). The branch keys on the file's
/// stored path, joining the same `collapsed` set as folders, so a sheet file can
/// be collapsed independently.
///
/// Folders holding no candidate (top-level or sub-asset) transitively are pruned,
/// and a collapsed folder / file branch contributes no descendant rows.
/// `collapsed` holds the paths the user has collapsed; the root is always open.
fn asset_folder_tree_rows(
    assets: &[&AssetEntry],
    collapsed: &HashSet<String>,
) -> Vec<ReferenceOptionRow> {
    // `folder_tree` / `assets_in_folder` take a slice of owned entries; clone the
    // borrowed candidates into one (the candidate set is small relative to a full
    // project, and this runs only when a picker is open).
    let owned: Vec<AssetEntry> = assets.iter().map(|asset| (*asset).clone()).collect();
    // Sub-assets grouped by the stored path of their owning file. A file branch
    // lives in that file's real folder; the folder tree must include those
    // folders even when the folder holds no top-level candidate, so the tree is
    // derived from the top-level candidates *plus* one synthetic placeholder per
    // owning file (its leaf is never emitted — only its folder participates).
    let subassets = subassets_by_owner(&owned);
    let mut tree_input: Vec<AssetEntry> = owned
        .iter()
        .filter(|asset| asset_path_is_top_level(&asset.path))
        .cloned()
        .collect();
    tree_input.extend(
        subassets
            .keys()
            .map(|owner| AssetEntry::new(String::new(), String::new(), String::new(), owner)),
    );
    let tree = asset_tree::folder_tree(&tree_input);

    let mut rows = Vec::new();
    // A folder shows only if every ancestor up to the root is expanded (not in
    // `collapsed`). The root ("") is always open.
    for folder in &tree {
        if !folder_chain_visible(&folder.path, collapsed) {
            continue;
        }
        let expanded = folder.path.is_empty() || !collapsed.contains(&folder.path);
        // Owning files whose own folder is this node, sorted by file name; each
        // gets a collapsible branch row with its sub-assets as leaves.
        let mut file_branches: Vec<&String> = subassets
            .keys()
            .filter(|owner| asset_tree::asset_parent_folder(owner) == folder.path)
            .collect();
        file_branches.sort_by(|a, b| owner_file_name(a).cmp(&owner_file_name(b)));
        // The implicit root carries no header row; its direct assets render at
        // depth 0 below. Every named folder gets a branch row carrying its
        // expanded state (so the UI draws the right chevron). A folder that holds
        // only sub-assets still has children (its file branches), so the chevron
        // and pruning treat it as non-empty.
        if !folder.path.is_empty() {
            rows.push(picker_folder_row(
                folder,
                expanded,
                !file_branches.is_empty(),
            ));
        }
        // A folder's contents appear one level deeper, but only when it is
        // expanded: first its direct top-level assets, then its file branches.
        if expanded {
            let mut direct = asset_tree::assets_in_folder(&owned, &folder.path, false);
            direct.sort_by(|a, b| asset_object_label(a).cmp(&asset_object_label(b)));
            let leaf_depth = folder.depth + 1;
            rows.extend(direct.iter().map(|asset| asset_leaf_row(asset, leaf_depth)));
            for owner in file_branches {
                let file_expanded = !collapsed.contains(owner);
                rows.push(file_branch_row(owner, leaf_depth, file_expanded));
                if file_expanded {
                    let mut leaves = subassets.get(owner).cloned().unwrap_or_default();
                    leaves.sort_by(|a, b| asset_object_label(a).cmp(&asset_object_label(b)));
                    rows.extend(
                        leaves
                            .iter()
                            .map(|asset| subasset_leaf_row(asset, owner, leaf_depth + 1)),
                    );
                }
            }
        }
    }
    rows
}

/// Group the sub-asset candidates (paths containing `#`) by the stored path of
/// their owning file (the prefix-less portion before `#`). Top-level candidates
/// are skipped. Each owner maps to the candidate entries packed in that file.
fn subassets_by_owner(
    assets: &[AssetEntry],
) -> std::collections::BTreeMap<String, Vec<AssetEntry>> {
    let mut owners: std::collections::BTreeMap<String, Vec<AssetEntry>> =
        std::collections::BTreeMap::new();
    for asset in assets {
        if asset_path_is_top_level(&asset.path) {
            continue;
        }
        owners
            .entry(asset_owner_file(&asset.path))
            .or_default()
            .push(asset.clone());
    }
    owners
}

/// Whether an asset path is a top-level file rather than a sub-asset. A
/// sub-asset path embeds its owning file as `<file>#<subname>`; a top-level path
/// has no `#`. Mirrors `asset_tree`'s own `is_top_level` (kept local so the fix
/// stays within the shell crate).
fn asset_path_is_top_level(path: &str) -> bool {
    !path.contains('#')
}

/// The owning file of a sub-asset path, in the same prefix-less stored form
/// `asset_tree` uses for folders: the portion before `#`, with any leading
/// `assets/` stripped so it agrees with [`asset_tree::asset_parent_folder`].
fn asset_owner_file(path: &str) -> String {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    source.trim_start_matches("assets/").to_string()
}

/// The display name of an owning file: its last path segment (e.g. `agent.png`).
fn owner_file_name(owner: &str) -> &str {
    owner.rsplit('/').next().unwrap_or(owner)
}

/// Whether every ancestor folder of `path` (excluding `path` itself) is expanded
/// (not in `collapsed`), so `path`'s own header row should be shown. The root is
/// always expanded, so a top-level folder is always visible.
fn folder_chain_visible(path: &str, collapsed: &HashSet<String>) -> bool {
    if path.is_empty() {
        return true;
    }
    let mut parent = asset_tree::asset_parent_folder(path);
    while !parent.is_empty() {
        if collapsed.contains(&parent) {
            return false;
        }
        parent = asset_tree::asset_parent_folder(&parent);
    }
    true
}

/// A folder branch row in the asset picker. `expanded` reflects the user's
/// collapse state and drives the chevron glyph. `has_subasset_files` is set when
/// the folder owns file branches that the synthetic `asset_count` cannot see, so
/// the chevron still shows for a sub-asset-only folder.
fn picker_folder_row(
    folder: &FolderNode,
    expanded: bool,
    has_subasset_files: bool,
) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(folder.name.as_str()),
        // The toggle callback reports this path; no asset is committed.
        value: SharedString::from(folder.path.as_str()),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth: folder.depth,
        is_folder: true,
        expanded,
        has_children: folder.has_children || folder.asset_count > 0 || has_subasset_files,
    }
}

/// A file branch row: a collapsible disclosure for one owning file (e.g. a
/// sprite sheet) whose sub-assets render as leaves beneath it. Shares the folder
/// branch's `is_folder` rendering and toggle path; the `value` is the file's
/// stored path, which joins the same collapsed set as a folder and commits
/// nothing.
fn file_branch_row(owner: &str, depth: i32, expanded: bool) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(owner_file_name(owner)),
        value: SharedString::from(owner),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth,
        is_folder: true,
        expanded,
        has_children: true,
    }
}

/// An asset leaf row: name as primary text, containing folder as dim secondary
/// text, kind for the leading icon, indented to `depth`.
fn asset_leaf_row(asset: &AssetEntry, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(asset_object_label(asset)),
        value: SharedString::from(asset.id.as_str()),
        path: SharedString::from(asset_tree::asset_parent_folder(&asset.path)),
        kind: SharedString::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

/// A sub-asset leaf row beneath its file branch. Same selectable shape and
/// committed `value` (the asset id) as [`asset_leaf_row`], but the dim secondary
/// text is the owning file's name rather than `asset_parent_folder`, which would
/// otherwise report a bogus `<file>#<group>` "folder" for a sub-name containing
/// a slash.
fn subasset_leaf_row(asset: &AssetEntry, owner: &str, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(asset_object_label(asset)),
        value: SharedString::from(asset.id.as_str()),
        path: SharedString::from(owner_file_name(owner)),
        kind: SharedString::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

/// Build the depth-annotated node-tree rows for the node picker. With an empty
/// `filter` this is a pre-order tree (mirroring the World Nodes panel's
/// indentation); a non-empty `filter` flattens to matching node leaves at depth
/// 0. Nodes have no collapse state in the picker, so the whole tree is shown.
fn node_tree_rows(nodes: &[SceneNode], filter: &str) -> Vec<ReferenceOptionRow> {
    if !filter.is_empty() {
        return nodes
            .iter()
            .filter(|node| reference_label_matches(&entity_label(node), filter))
            .map(|node| node_leaf_row(node, 0))
            .collect();
    }
    let mut rows = Vec::with_capacity(nodes.len());
    let mut stack: Vec<(usize, i32)> = root_indices_sorted(nodes)
        .into_iter()
        .rev()
        .map(|index| (index, 0))
        .collect();
    while let Some((index, depth)) = stack.pop() {
        rows.push(node_leaf_row(&nodes[index], depth));
        for child_index in child_indices_sorted(nodes, &nodes[index].id)
            .into_iter()
            .rev()
        {
            stack.push((child_index, depth + 1));
        }
    }
    rows
}

/// A single selectable node leaf row in the node picker.
fn node_leaf_row(node: &SceneNode, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(entity_label(node)),
        value: SharedString::from(node.id.as_str()),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

/// Case-insensitive substring match against an already-lowercased filter. An
/// empty filter matches everything.
fn reference_label_matches(label: &str, filter: &str) -> bool {
    filter.is_empty() || label.to_lowercase().contains(filter)
}

fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.trim().is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
    }
}

fn component_option_path(descriptor: &ComponentDescriptor) -> String {
    if descriptor.key.as_str() == descriptor.name {
        descriptor.name.clone()
    } else {
        format!("{} ({})", descriptor.name, descriptor.key)
    }
}

fn component_category_label(category: &ComponentCategory) -> String {
    match category {
        ComponentCategory::Core => "Core".to_string(),
        ComponentCategory::Rendering => "Rendering".to_string(),
        ComponentCategory::Physics => "Physics".to_string(),
        ComponentCategory::Audio => "Audio".to_string(),
        ComponentCategory::Animation => "Animation".to_string(),
        ComponentCategory::Input => "Input".to_string(),
        ComponentCategory::Ui => "UI".to_string(),
        ComponentCategory::Scripting => "Script".to_string(),
        ComponentCategory::Editor => "Editor".to_string(),
        ComponentCategory::Tooling => "Tooling".to_string(),
        ComponentCategory::Custom(name) => name.clone(),
    }
}

fn component_descriptor_matches(descriptor: &ComponentDescriptor, filter: &str) -> bool {
    filter.is_empty()
        || descriptor.name.to_lowercase().contains(filter)
        || descriptor.display_name.to_lowercase().contains(filter)
        || descriptor.key.as_str().to_lowercase().contains(filter)
        || component_category_label(&descriptor.category)
            .to_lowercase()
            .contains(filter)
}

fn script_matches(behavior: &ScriptBehaviorEntry, filter: &str) -> bool {
    filter.is_empty()
        || behavior.simple_name.to_lowercase().contains(filter)
        || behavior.full_name.to_lowercase().contains(filter)
}

fn component_picker_message(snapshot: &EditorPanelSnapshot) -> String {
    if snapshot.component_descriptors.is_empty() {
        if let Some(error) = &snapshot.script_behavior_discovery_error {
            return error.clone();
        }
    }
    "No attachable components".to_string()
}

fn is_internal_node_section(section: &InspectorSection) -> bool {
    section.kind == SectionKind::Intrinsic
        && !section.fields.is_empty()
        && section.fields.iter().all(is_internal_node_field)
}

#[cfg(test)]
fn inspector_section_rows(
    section: &InspectorSection,
    options: &InspectorOptions<'_>,
) -> Vec<InspectorRow> {
    inspector_section_rows_for_mode(section, options, false)
}

fn inspector_section_rows_for_mode(
    section: &InspectorSection,
    options: &InspectorOptions<'_>,
    include_internal: bool,
) -> Vec<InspectorRow> {
    if is_internal_node_section(section) {
        if !include_internal {
            return Vec::new();
        }
    }
    let mut rows = vec![section_header_row(section)];
    if !section.collapsed {
        let fields = section
            .fields
            .iter()
            .filter(|field| include_internal || !is_internal_node_field(field))
            .collect::<Vec<_>>();
        let mut emitted_color_prefixes = HashSet::new();
        for field in fields.iter().copied() {
            if let Some((prefix, _)) = color_channel_parts(&field.name) {
                if emitted_color_prefixes.insert(prefix.to_string()) {
                    if let Some(row) = rgba_row(prefix, &fields) {
                        rows.push(row);
                        continue;
                    }
                } else {
                    continue;
                }
            }
            rows.push(inspector_row(field, options));
        }
    }
    rows
}

fn is_internal_node_field(field: &InspectorField) -> bool {
    field.group == "Node"
}

fn color_channel_parts(name: &str) -> Option<(&str, char)> {
    let (prefix, channel) = name.split_at(name.len().checked_sub(1)?);
    let channel = channel.chars().next()?;
    if prefix.is_empty() || !matches!(channel, 'R' | 'G' | 'B' | 'A') {
        return None;
    }
    Some((prefix, channel))
}

fn find_color_channel<'a>(
    fields: &'a [&'a InspectorField],
    prefix: &str,
    channel: char,
) -> Option<&'a InspectorField> {
    fields.iter().copied().find(|field| {
        color_channel_parts(&field.name)
            .map(|(candidate, candidate_channel)| {
                candidate == prefix && candidate_channel == channel
            })
            .unwrap_or(false)
    })
}

fn rgba_row(prefix: &str, fields: &[&InspectorField]) -> Option<InspectorRow> {
    let r = find_color_channel(fields, prefix, 'R')?;
    let g = find_color_channel(fields, prefix, 'G')?;
    let b = find_color_channel(fields, prefix, 'B')?;
    let a = find_color_channel(fields, prefix, 'A')?;
    let value = format!("{}, {}, {}, {}", r.value, g.value, b.value, a.value);
    let editable = r.editable && g.editable && b.editable && a.editable;
    Some(InspectorRow {
        group: SharedString::from(r.group.as_str()),
        name: SharedString::from(prefix),
        value: SharedString::from(value.as_str()),
        editable,
        field_key: SharedString::from(r.field_key.as_str()),
        component: SharedString::from(r.component.as_str()),
        editor_kind: SharedString::from("rgba"),
        script: r.is_script,
        variants: vec_model(Vec::new()),
        value_x: SharedString::from(r.value.as_str()),
        value_y: SharedString::from(g.value.as_str()),
        value_z: SharedString::from(b.value.as_str()),
        value_w: SharedString::from(a.value.as_str()),
        field_key_x: SharedString::from(r.field_key.as_str()),
        field_key_y: SharedString::from(g.field_key.as_str()),
        field_key_z: SharedString::from(b.field_key.as_str()),
        field_key_w: SharedString::from(a.field_key.as_str()),
        swatch_color: rgba_swatch(&r.value, &g.value, &b.value, &a.value),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: r.is_overridden || g.is_overridden || b.is_overridden || a.is_overridden,
        revert_value: SharedString::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        // A merged packed-RGBA row is never an array element.
        array_index: -1,
        // A packed-RGBA row is never an asset reference.
        asset_type: SharedString::new(),
    })
}

/// The asset/node lists a reference row resolves against. The searchable picker
/// itself reads `reference_options` from the bridge; these borrowed slices only
/// resolve a stored UUID to its display label (and detect bare asset references)
/// while building each row, without an extra allocation.
struct InspectorOptions<'a> {
    assets: &'a [AssetEntry],
    scene_nodes: &'a [SceneNode],
}

impl<'a> InspectorOptions<'a> {
    fn from_snapshot(snapshot: &'a EditorPanelSnapshot) -> Self {
        Self {
            assets: &snapshot.assets,
            scene_nodes: &snapshot.scene_nodes,
        }
    }
}

/// Compact label for object-reference fields. The picker tree shows the asset
/// name as primary text with the containing folder dim beneath it; the inline
/// field itself follows Unity's object-slot convention and shows the same name.
fn asset_object_label(asset: &AssetEntry) -> String {
    if !asset.name.trim().is_empty() {
        asset.name.clone()
    } else if !asset.path.trim().is_empty() {
        asset.path.clone()
    } else {
        asset.id.clone()
    }
}

/// Picker label for a world node: its name, falling back to the id when the
/// name is empty (entities have no filesystem path to show).
fn entity_label(node: &SceneNode) -> String {
    if node.name.trim().is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    }
}

/// Parse a "r, g, b[, a]" color field into a Slint color. Components are 0..1
/// floats split on commas or whitespace; a 3-component value implies alpha 1.0.
/// Empty or malformed input yields a fully transparent color so a broken value
/// is visibly distinct from an opaque one rather than silently wrong.
fn parse_swatch_color(value: &str) -> Color {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != 3 && parts.len() != 4 {
        return Color::from_argb_u8(0, 0, 0, 0);
    }
    let mut channels = [0.0_f32; 4];
    channels[3] = 1.0;
    for (slot, part) in channels.iter_mut().zip(parts.iter()) {
        match part.trim().parse::<f32>() {
            Ok(parsed) => *slot = parsed,
            Err(_) => return Color::from_argb_u8(0, 0, 0, 0),
        }
    }
    Color::from_argb_f32(channels[3], channels[0], channels[1], channels[2])
}

fn rgba_swatch(r: &str, g: &str, b: &str, a: &str) -> Color {
    parse_swatch_color(&format!("{r}, {g}, {b}, {a}"))
}

/// Select the assets shown in the browser grid for `folder`, honoring `filter`.
///
/// An empty (or whitespace-only) filter keeps the default browser behavior:
/// the assets whose immediate parent is `folder` (non-recursive). A non-empty
/// filter searches the whole folder subtree (recursive) and retains the assets
/// whose name contains the filter, case-insensitively. The result is unsorted;
/// callers order it for display.
fn filtered_assets_in_folder<'a>(
    assets: &'a [AssetEntry],
    folder: &str,
    filter: &str,
) -> Vec<&'a AssetEntry> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return asset_tree::assets_in_folder(assets, folder, false);
    }
    asset_tree::assets_in_folder(assets, folder, true)
        .into_iter()
        .filter(|asset| asset.name.to_lowercase().contains(&needle))
        .collect()
}

/// Build the grid model for the assets in the current browser folder, honoring
/// the active search text, sorted by name, with a thumbnail per asset.
fn set_assets(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot, thumbs: &ThumbnailCache) {
    let filter = bridge.get_asset_filter();
    let mut assets = filtered_assets_in_folder(
        &snapshot.assets,
        &snapshot.asset_browser_folder,
        filter.as_str(),
    );
    assets.sort_by(|a, b| a.name.cmp(&b.name));
    let rows = assets
        .into_iter()
        .map(|asset| {
            asset_row(
                asset,
                &snapshot.selected_asset_id,
                thumbs,
                &snapshot.project_path,
            )
        })
        .collect::<Vec<_>>();
    bridge.set_asset_rows(vec_model(rows));
}

/// Build the folder-tree model from the derived asset folders.
fn set_folders(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let rows = asset_tree::folder_tree(&snapshot.assets)
        .iter()
        .map(|node| folder_row(node, &snapshot.asset_browser_folder))
        .collect::<Vec<_>>();
    bridge.set_folder_rows(vec_model(rows));
}

/// Build the folder items shown in the asset browser's right pane. This mirrors
/// Unity's Project pane: selecting a folder shows both immediate child folders
/// and direct assets inside that folder.
fn set_asset_child_folders(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let selected = asset_tree::normalize_folder_arg(&snapshot.asset_browser_folder);
    let rows = asset_tree::folder_tree(&snapshot.assets)
        .iter()
        .filter(|node| {
            !node.path.is_empty() && asset_tree::asset_parent_folder(&node.path) == selected
        })
        .map(|node| folder_row(node, ""))
        .collect::<Vec<_>>();
    bridge.set_asset_child_folder_rows(vec_model(rows));
}

/// Mirror the current browser folder for the breadcrumb.
fn set_asset_browser_folder(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_asset_browser_folder(SharedString::from(snapshot.asset_browser_folder.as_str()));
}

fn set_console(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let rows = snapshot
        .console_entries
        .iter()
        .map(console_row)
        .collect::<Vec<_>>();
    bridge.set_console_rows(vec_model(rows));
}

fn set_tasks(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_task_rows(vec_model(task_rows(snapshot)));
}

/// Map the snapshot's job queue into the Tasks panel rows. Pure so it can be unit
/// tested without a window; [`set_tasks`] just pushes the result onto the bridge.
fn task_rows(snapshot: &EditorPanelSnapshot) -> Vec<TaskRow> {
    snapshot.jobs.iter().map(task_row).collect()
}

fn task_row(job: &EditorJobSnapshot) -> TaskRow {
    let status = task_status_label(&job.status);
    TaskRow {
        id: job.id.as_u64() as i32,
        label: SharedString::from(job.label.as_str()),
        status: SharedString::from(status),
        progress: i32::from(job.progress_percent),
        message: SharedString::from(job.message.as_str()),
        is_running: job.status == EditorJobStatus::Running,
        is_failed: job.status == EditorJobStatus::Failed,
    }
}

fn set_project(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_project_name(project_label(snapshot));
    set_data_asset_types(bridge, snapshot);
}

/// Mirror the harvested data-asset type names into the bridge model that drives the
/// "New Data Asset" menu. Refreshed on every Project/Assets sync so a freshly built
/// schema populates the picker without a manual reload.
fn set_data_asset_types(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    let rows: Vec<SharedString> = snapshot
        .data_asset_types
        .iter()
        .map(|name| SharedString::from(name.as_str()))
        .collect();
    bridge.set_data_asset_types(ModelRc::from(Rc::new(VecModel::from(rows))));
}

fn set_history(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_can_save(snapshot.can_save_world);
    bridge.set_can_undo(snapshot.can_undo);
    bridge.set_can_redo(snapshot.can_redo);
    bridge.set_undo_label(SharedString::from(snapshot.undo_label.as_str()));
    bridge.set_redo_label(SharedString::from(snapshot.redo_label.as_str()));
}

fn set_viewport_status(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_viewport_status(SharedString::from(snapshot.viewport_status.as_str()));
}

/// Mirror whether a world node is currently selected. Drives the enabled state
/// of the selection-dependent hierarchy/inspector actions in the UI.
fn set_selection(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_has_selection(!snapshot.selected_node_id.is_empty());
}

/// Mirror whether an asset is currently selected and expose its name. Drives the
/// enabled state of the selection-dependent asset actions and seeds the rename
/// field. The snapshot has no `selected_asset_name`, so it is derived here by
/// matching the selected id against the asset list.
fn set_asset_selection(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
    bridge.set_has_asset_selection(!snapshot.selected_asset_id.is_empty());
    let fields = selected_asset_fields(snapshot);
    bridge.set_selected_asset_name(SharedString::from(fields.name.as_str()));
    bridge.set_selected_asset_kind(SharedString::from(fields.kind.as_str()));
    bridge.set_selected_asset_path(SharedString::from(fields.path.as_str()));
    bridge.set_selected_asset_state(SharedString::from(fields.state.as_str()));
    bridge.set_selected_asset_labels(SharedString::from(fields.labels.as_str()));
}

/// The selection-strip strings for the currently selected asset. The snapshot has
/// no precomputed `selected_asset_*`, so each is derived here by matching the
/// selected id against the asset list; everything is empty when nothing matches.
/// `labels` joins the asset's (already normalized) labels with ", ".
#[derive(Default)]
struct SelectedAssetFields {
    name: String,
    kind: String,
    path: String,
    state: String,
    labels: String,
}

fn selected_asset_fields(snapshot: &EditorPanelSnapshot) -> SelectedAssetFields {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| SelectedAssetFields {
            name: asset.name.clone(),
            kind: asset.kind.clone(),
            path: asset.path.clone(),
            state: asset_state_label(&asset.lifecycle_state).to_string(),
            labels: asset.labels.join(", "),
        })
        .unwrap_or_default()
}

/// Project name decorated with a dirty marker so the chrome reflects unsaved
/// edits without a dedicated property.
fn project_label(snapshot: &EditorPanelSnapshot) -> SharedString {
    if snapshot.is_project_dirty {
        SharedString::from(format!("{} *", snapshot.project_name))
    } else {
        SharedString::from(snapshot.project_name.as_str())
    }
}

fn inspector_row(field: &InspectorField, options: &InspectorOptions) -> InspectorRow {
    let variants = field
        .enum_variants
        .iter()
        .map(|variant| SharedString::from(variant.as_str()))
        .collect::<Vec<_>>();
    let mut editor_kind = field.editor_kind.clone();
    // Enum rows highlight the selected variant by index; reference rows use
    // `raw_value` instead, so this stays -1 for them.
    let selected_index = field
        .enum_variants
        .iter()
        .position(|variant| variant == &field.value)
        .map(|index| index as i32)
        .unwrap_or(-1);

    // Reference editors override the displayed value (UUID -> human label) and
    // carry the raw UUID in `raw_value` so the searchable picker can highlight
    // the selected option; the color editor derives a swatch preview. Every
    // other kind keeps the raw value with an empty `raw_value`.
    let mut value = SharedString::from(field.value.as_str());
    let mut raw_value = SharedString::new();
    let mut swatch_color = Color::from_argb_u8(0, 0, 0, 0);
    let mut values = split_scalar_values(&field.value);

    match field.editor_kind.as_str() {
        "color" => {
            swatch_color = parse_swatch_color(&field.value);
            editor_kind = "rgba".to_string();
            if values.len() == 3 {
                values.push("1".to_string());
            }
        }
        "asset" => {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(resolve_reference_label(
                &field.value,
                options
                    .assets
                    .iter()
                    .map(|asset| (asset.id.as_str(), asset)),
                asset_object_label,
            ));
        }
        "node" => {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(resolve_reference_label(
                &field.value,
                options
                    .scene_nodes
                    .iter()
                    .map(|node| (node.id.as_str(), node)),
                entity_label,
            ));
        }
        _ => {}
    }

    if !matches!(field.editor_kind.as_str(), "asset" | "node")
        && field.group != "Asset"
        && !field.value.is_empty()
    {
        if let Some(index) = options
            .assets
            .iter()
            .position(|asset| asset.id == field.value)
        {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(asset_object_label(&options.assets[index]));
            editor_kind = "asset".to_string();
        }
    }

    if field.group == "Transform" && matches!(field.field_key.as_str(), "position" | "scale") {
        editor_kind = "vec3".to_string();
    } else if field.group == "Transform" && field.field_key == "rotation" {
        editor_kind = "quat".to_string();
    }

    values.resize(4, String::new());

    InspectorRow {
        group: SharedString::from(field.group.as_str()),
        name: SharedString::from(field.name.as_str()),
        value,
        editable: field.editable,
        field_key: SharedString::from(field.field_key.as_str()),
        component: SharedString::from(field.component.as_str()),
        editor_kind: SharedString::from(editor_kind.as_str()),
        script: field.is_script,
        variants: vec_model(variants),
        value_x: SharedString::from(values[0].as_str()),
        value_y: SharedString::from(values[1].as_str()),
        value_z: SharedString::from(values[2].as_str()),
        value_w: SharedString::from(values[3].as_str()),
        field_key_x: SharedString::from(field.field_key.as_str()),
        field_key_y: SharedString::from(field.field_key.as_str()),
        field_key_z: SharedString::from(field.field_key.as_str()),
        field_key_w: SharedString::from(field.field_key.as_str()),
        swatch_color,
        raw_value,
        selected_index,
        is_overridden: field.is_overridden,
        revert_value: SharedString::from(field.revert_value.as_deref().unwrap_or("")),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        // Forwarded so the "array-header" row and each expanded element row render
        // their add / move / remove structure-op buttons keyed off this index.
        array_index: field.array_index,
        // Surfaced so the reference picker, opened from this row, can scope its
        // list to the expected asset kind.
        asset_type: SharedString::from(field.asset_type.as_deref().unwrap_or("")),
    }
}

fn split_scalar_values(value: &str) -> Vec<String> {
    value
        .split([',', ' '])
        .filter_map(|part| {
            let trimmed = part.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .collect()
}

/// Build the pseudo-row that renders a collapsible section header. `field_key`
/// carries the section fold key the toggle callback reports.
fn section_header_row(section: &InspectorSection) -> InspectorRow {
    InspectorRow {
        group: SharedString::from(section.title.as_str()),
        name: SharedString::new(),
        value: SharedString::new(),
        editable: false,
        field_key: SharedString::from(section.fold_key.as_str()),
        component: SharedString::from(section.component.as_str()),
        editor_kind: SharedString::from("section-header"),
        script: matches!(section.kind, SectionKind::Script),
        variants: vec_model(Vec::new()),
        value_x: SharedString::new(),
        value_y: SharedString::new(),
        value_z: SharedString::new(),
        value_w: SharedString::new(),
        field_key_x: SharedString::new(),
        field_key_y: SharedString::new(),
        field_key_z: SharedString::new(),
        field_key_w: SharedString::new(),
        swatch_color: Color::from_argb_u8(0, 0, 0, 0),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: false,
        revert_value: SharedString::new(),
        is_modified: section.is_modified,
        collapsed: section.collapsed,
        is_removable: section.is_removable,
        enabled: section.enabled,
        // Section headers are not array elements.
        array_index: -1,
        // Section headers are not asset references.
        asset_type: SharedString::new(),
    }
}

/// Resolve a stored reference UUID to its display label. An empty id is the
/// unset state and reads "None" (matching the picker's clear entry); when a
/// non-empty id matches no candidate (a dangling or unknown reference) the raw
/// id is surfaced as "missing: <id>" so the bare UUID only ever appears in
/// this exception path.
fn resolve_reference_label<'a, T: 'a>(
    id: &str,
    candidates: impl Iterator<Item = (&'a str, &'a T)>,
    label: impl Fn(&T) -> String,
) -> String {
    if id.is_empty() {
        return "None".to_string();
    }
    for (candidate_id, item) in candidates {
        if candidate_id == id {
            return label(item);
        }
    }
    format!("missing: {id}")
}

fn asset_row(
    asset: &AssetEntry,
    selected_asset_id: &str,
    thumbs: &ThumbnailCache,
    project_path: &str,
) -> AssetRow {
    // Image assets carry a real decoded preview; every other kind shows its
    // Heroicon glyph instead of the flat placeholder swatch. `is_image_path`
    // matches the same set the thumbnail cache decodes, so the two stay in step.
    let has_thumbnail = is_image_path(&asset.path);
    AssetRow {
        id: SharedString::from(asset.id.as_str()),
        name: SharedString::from(asset.name.as_str()),
        kind: SharedString::from(asset.kind.as_str()),
        state: SharedString::from(asset_state_label(&asset.lifecycle_state)),
        path: SharedString::from(asset.path.as_str()),
        thumbnail: thumbs.thumbnail_for(asset, project_path),
        icon: SharedString::from(asset_icon(asset)),
        has_thumbnail,
        selected: !selected_asset_id.is_empty() && asset.id == selected_asset_id,
    }
}

/// Convert a derived folder node into a UI row. The root's display name is
/// "Assets" so the tree has a sensible labeled top node.
fn folder_row(node: &FolderNode, selected_folder: &str) -> FolderRow {
    let name = if node.path.is_empty() {
        "Assets".to_string()
    } else {
        node.name.clone()
    };
    FolderRow {
        path: SharedString::from(node.path.as_str()),
        name: SharedString::from(name),
        depth: node.depth,
        asset_count: node.asset_count as i32,
        selected: node.path == selected_folder,
    }
}

fn console_row(entry: &ConsoleEntry) -> ConsoleRow {
    ConsoleRow {
        level: SharedString::from(console_level_label(&entry.level)),
        message: SharedString::from(entry.message.as_str()),
        source: SharedString::from(entry.source.as_str()),
    }
}

/// Short, stable display strings for asset lifecycle states.
fn asset_state_label(state: &AssetLifecycleState) -> &'static str {
    match state {
        AssetLifecycleState::Registered => "Registered",
        AssetLifecycleState::Imported => "Imported",
        AssetLifecycleState::ImportStale => "Stale",
        AssetLifecycleState::SourceMissing => "Missing",
    }
}

/// Short display strings for console levels. The Slint side matches on these
/// exact words ("Error"/"Warn") to pick row colors.
fn console_level_label(level: &ConsoleLevel) -> &'static str {
    match level {
        ConsoleLevel::Info => "Info",
        ConsoleLevel::Warn => "Warn",
        ConsoleLevel::Error => "Error",
    }
}

/// Lowercase status words for Tasks-panel rows. The Slint side compares against
/// these exact strings ("running"/"failed"/...) to pick the row's status-dot
/// color; `TaskRow` also carries precomputed `is-running`/`is-failed` booleans.
fn task_status_label(status: &EditorJobStatus) -> &'static str {
    match status {
        EditorJobStatus::Queued => "queued",
        EditorJobStatus::Running => "running",
        EditorJobStatus::Succeeded => "done",
        EditorJobStatus::Failed => "failed",
        EditorJobStatus::Cancelled => "cancelled",
    }
}

/// Flatten the world-node tree into the rows the hierarchy panel renders.
///
/// With an empty `filter`, this is a pre-order, depth-annotated, order-respecting
/// tree that stops descending into any node in `collapsed`. With a non-empty
/// `filter` it degrades to a flat list of matching nodes (depth 0): a plain
/// substring match on the node name, or an `s:<script>` prefix to match attached
/// script names.
///
/// A row is highlighted when it is the active node (`active_id`) or, when the
/// active node is itself part of the multi-selection set, any member of that set.
/// Gating on "the set contains the active node" means a stale set left over from
/// an unrelated command is ignored until the next explicit selection.
fn flatten_hierarchy(
    nodes: &[SceneNode],
    active_id: &str,
    collapsed: &HashSet<String>,
    selected_ids: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let use_set = !active_id.is_empty() && selected_ids.contains(active_id);
    let is_selected = |id: &str| id == active_id || (use_set && selected_ids.contains(id));

    let filter = filter.trim();
    if !filter.is_empty() {
        let filter_lc = filter.to_lowercase();
        let script_query = filter_lc
            .strip_prefix("s:")
            .map(|query| query.trim().to_string());
        let mut rows = Vec::new();
        for index in preorder_indices(nodes) {
            let node = &nodes[index];
            let matches = if let Some(query) = &script_query {
                node.scripts
                    .keys()
                    .any(|script| script.to_lowercase().contains(query.as_str()))
            } else {
                node.name.to_lowercase().contains(filter_lc.as_str())
                    || node
                        .scripts
                        .keys()
                        .any(|script| script.to_lowercase().contains(filter_lc.as_str()))
            };
            if matches {
                let row_index = rows.len() as i32;
                rows.push(HierarchyRow {
                    id: SharedString::from(node.id.as_str()),
                    name: SharedString::from(node.name.as_str()),
                    depth: 0,
                    selected: is_selected(&node.id),
                    index: row_index,
                    has_children: false,
                    expanded: true,
                    active: node.active,
                    script_count: node.scripts.len() as i32,
                });
            }
        }
        return rows;
    }

    let mut rows = Vec::with_capacity(nodes.len());
    let mut stack: Vec<(usize, i32)> = root_indices_sorted(nodes)
        .into_iter()
        .rev()
        .map(|index| (index, 0))
        .collect();

    while let Some((index, depth)) = stack.pop() {
        let node = &nodes[index];
        let children = child_indices_sorted(nodes, &node.id);
        let has_children = !children.is_empty();
        let expanded = !collapsed.contains(&node.id);
        let row_index = rows.len() as i32;
        rows.push(HierarchyRow {
            id: SharedString::from(node.id.as_str()),
            name: SharedString::from(node.name.as_str()),
            depth,
            selected: is_selected(&node.id),
            index: row_index,
            has_children,
            expanded,
            active: node.active,
            script_count: node.scripts.len() as i32,
        });

        // Push children in reverse sorted order so they pop in ascending order;
        // a collapsed node contributes no rows for its subtree.
        if expanded {
            for child_index in children.into_iter().rev() {
                stack.push((child_index, depth + 1));
            }
        }
    }

    rows
}

/// Full pre-order traversal of the world-node tree (ignoring collapse), used to keep
/// filtered results in a stable, tree-like order.
fn preorder_indices(nodes: &[SceneNode]) -> Vec<usize> {
    let mut out = Vec::with_capacity(nodes.len());
    let mut stack: Vec<usize> = root_indices_sorted(nodes).into_iter().rev().collect();
    while let Some(index) = stack.pop() {
        out.push(index);
        for child_index in child_indices_sorted(nodes, &nodes[index].id)
            .into_iter()
            .rev()
        {
            stack.push(child_index);
        }
    }
    out
}

fn root_indices_sorted(nodes: &[SceneNode]) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent_id.is_none())
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].order, index));
    indices
}

fn child_indices_sorted(nodes: &[SceneNode], parent_id: &str) -> Vec<usize> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent_id.as_deref() == Some(parent_id))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_key(|&index| (nodes[index].order, index));
    indices
}

fn vec_model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

// --- Profiler panel ---------------------------------------------------------
//
// Unlike the panels above, the profiler is NOT snapshot-driven: its data is live
// engine telemetry read from the viewport renderer each tick (see `main.rs`), so
// it has no `EditorRefreshHint` and is not wired into `sync_all`/`sync_hints`.

/// One-frame budget at 60 fps; frames above this color their bar red.
const FRAME_BUDGET_US: f64 = 16_600.0;

/// Push a profiler snapshot into the bridge's panel models. `follow_live`/
/// `enabled` re-assert the control checkboxes each tick so they track the shell's
/// state. The Profiler panel (wherever it is docked) reads these directly.
pub fn sync_profiler(
    window: &impl BridgeSurface,
    snap: &ProfilerSnapshot,
    follow_live: bool,
    enabled: bool,
) {
    let bridge = window.editor_bridge();
    let selected = snap.selected_detail.as_ref().map(|d| d.frame_number);
    bridge.set_frame_summary_rows(vec_model(frame_summary_rows(&snap.summaries, selected)));

    match snap.selected_detail.as_ref() {
        Some(detail) => {
            bridge.set_phase_rows(vec_model(phase_rows(detail)));
            bridge.set_system_rows(vec_model(system_rows(detail)));
            bridge.set_span_rows(vec_model(span_rows(detail)));
            bridge.set_gpu_pass_rows(vec_model(gpu_pass_rows(detail)));
            bridge.set_profiler_status(SharedString::from(profiler_status(detail)));
        }
        None => {
            bridge.set_phase_rows(vec_model(Vec::<PhaseRow>::new()));
            bridge.set_system_rows(vec_model(Vec::<SystemRow>::new()));
            bridge.set_span_rows(vec_model(Vec::<SpanRow>::new()));
            bridge.set_gpu_pass_rows(vec_model(Vec::<GpuPassRow>::new()));
            bridge.set_profiler_status(SharedString::from("No frames captured"));
        }
    }

    bridge.set_profiler_follow_live(follow_live);
    bridge.set_profiler_enabled(enabled);
}

/// Format microseconds as a millisecond string (µs-precision, so sub-ms systems
/// remain legible).
fn fmt_ms(us: f64) -> String {
    format!("{:.3} ms", us / 1000.0)
}

/// Timeline bars for the recent frames. Heights normalize to the tallest frame
/// in the window; over-budget frames flag red; `selected` marks the pinned bar.
fn frame_summary_rows(summaries: &[FrameSummary], selected: Option<u64>) -> Vec<FrameSummaryRow> {
    let max_us = summaries
        .iter()
        .map(|s| s.total_us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    summaries
        .iter()
        .map(|s| FrameSummaryRow {
            frame: s.frame_number as i32,
            height_frac: (s.total_us / max_us).clamp(0.0, 1.0) as f32,
            over_budget: s.total_us > FRAME_BUDGET_US,
            selected: selected == Some(s.frame_number),
        })
        .collect()
}

/// The 7 scheduler phases with bars normalized to the longest phase.
fn phase_rows(detail: &FrameDetail) -> Vec<PhaseRow> {
    let max_us = detail
        .phases
        .iter()
        .map(|(_, us)| us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    detail
        .phases
        .iter()
        .map(|(name, us)| PhaseRow {
            name: SharedString::from(name),
            ms_text: SharedString::from(fmt_ms(us)),
            frac: (us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Per-system timings, longest-first, bars normalized to the longest system.
fn system_rows(detail: &FrameDetail) -> Vec<SystemRow> {
    let mut systems = detail.systems.clone();
    systems.sort_by(|a, b| {
        b.duration_us
            .partial_cmp(&a.duration_us)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let max_us = systems
        .iter()
        .map(|s| s.duration_us)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    systems
        .iter()
        .map(|s| SystemRow {
            name: SharedString::from(s.name.as_str()),
            phase: SharedString::from(s.phase.as_str()),
            ms_text: SharedString::from(fmt_ms(s.duration_us)),
            frac: (s.duration_us / max_us).clamp(0.0, 1.0) as f32,
        })
        .collect()
}

/// Custom spans in recorded order, depth preserved for tree indentation.
fn span_rows(detail: &FrameDetail) -> Vec<SpanRow> {
    detail
        .spans
        .iter()
        .map(|s| SpanRow {
            name: SharedString::from(s.name.as_str()),
            depth: s.depth as i32,
            ms_text: SharedString::from(fmt_ms(s.duration_us)),
        })
        .collect()
}

/// GPU pass timings (empty in v1 until the render path emits them).
fn gpu_pass_rows(detail: &FrameDetail) -> Vec<GpuPassRow> {
    detail
        .gpu_passes
        .iter()
        .map(|p| GpuPassRow {
            name: SharedString::from(p.name.as_str()),
            ms_text: SharedString::from(fmt_ms(p.duration_us)),
        })
        .collect()
}

/// Selected-frame summary line, e.g. "Frame 1234 | 16.20 ms (61 fps)".
fn profiler_status(detail: &FrameDetail) -> String {
    let ms = detail.total_us / 1000.0;
    let fps = if detail.total_us > 0.0 {
        1_000_000.0 / detail.total_us
    } else {
        0.0
    };
    format!(
        "Frame {} | {:.2} ms ({:.0} fps)",
        detail.frame_number, ms, fps
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor::state::{InspectorField, SectionKind};
    use slint::Model;

    fn node(id: &str, name: &str, parent: Option<&str>, order: i32) -> SceneNode {
        SceneNode::new(id, name)
            .with_parent_id(parent.map(str::to_string))
            .with_order(order)
    }

    fn node_with_scripts(
        id: &str,
        name: &str,
        parent: Option<&str>,
        order: i32,
        scripts: &[&str],
    ) -> SceneNode {
        let mut node = node(id, name, parent, order);
        for script in scripts {
            node.scripts.insert(
                (*script).to_string(),
                toml::Value::Table(toml::Table::new()),
            );
        }
        node
    }

    /// Build an `InspectorOptions` over the given asset/node slices, mirroring
    /// what `from_snapshot` produces but without needing a full snapshot.
    fn options<'a>(assets: &'a [AssetEntry], scene_nodes: &'a [SceneNode]) -> InspectorOptions<'a> {
        InspectorOptions {
            assets,
            scene_nodes,
        }
    }

    fn ref_field(editor_kind: &str, value: &str) -> InspectorField {
        let mut field = InspectorField::new("TypedSample", "Field", value);
        field.editable = true;
        field.field_key = "field".to_string();
        field.component = "TypedSample".to_string();
        field.editor_kind = editor_kind.to_string();
        field
    }

    /// An editable "Material" inspector field as editor-core emits them on asset
    /// inspection: `group == "Material"`, empty `component`, `editable == true`,
    /// and `field_key` equal to the raw TOML key. The empty component is what
    /// routes the row's widget to the asset-edit callback for an asset target.
    fn material_field(name: &str, key: &str, value: &str, editor_kind: &str) -> InspectorField {
        let mut field = InspectorField::new("Material", name, value);
        field.editable = true;
        field.field_key = key.to_string();
        field.component = String::new();
        field.editor_kind = editor_kind.to_string();
        field
    }

    /// Flatten a reference-option list into `(label, value)` pairs for assertions.
    fn ref_option_pairs(rows: &[ReferenceOptionRow]) -> Vec<(String, String)> {
        rows.iter()
            .map(|row| (row.label.to_string(), row.value.to_string()))
            .collect()
    }

    /// Flatten a reference-option list into `(label, value, depth, is_folder)`
    /// tuples for asserting the tree shape.
    fn ref_option_tree(rows: &[ReferenceOptionRow]) -> Vec<(String, String, i32, bool)> {
        rows.iter()
            .map(|row| {
                (
                    row.label.to_string(),
                    row.value.to_string(),
                    row.depth,
                    row.is_folder,
                )
            })
            .collect()
    }

    /// The "fully expanded" collapsed-folder set the picker opens with: empty, so
    /// every folder shows its contents.
    fn no_collapsed() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn component_options_use_native_components_and_compiled_scripts_not_script_assets() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![node("node-1", "Player", None, 0)]);
        state.select_node("node-1");
        state.set_assets(vec![AssetEntry::new(
            "script-asset",
            "Fake.cs",
            "Script",
            "assets/scripts/Fake.cs",
        )]);
        state.set_script_behavior_manifest(
            vec![ScriptBehaviorEntry {
                full_name: "Game.RealBehavior".to_string(),
                simple_name: "RealBehavior".to_string(),
                type_id: 1,
                callback_mask: 0,
                dimension: None,
            }],
            None,
        );
        let mut descriptor = ComponentDescriptor::new(
            acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
            "Health",
            "Health",
            ComponentCategory::Core,
            acacia_api_desc::ComponentClassification::authoring(),
            acacia_api_desc::ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(acacia_api_desc::FieldDescriptor::new(
                "value",
                "Value",
                acacia_api_desc::FieldType::F32,
            ));
        let mut manifest = acacia_api_desc::DescriptorManifest::new();
        manifest.components.push(descriptor);
        state.set_component_manifest(manifest);
        let snapshot = state.snapshot();

        let rows = component_options(&snapshot, "");

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind.as_str(), "Component");
        assert_eq!(rows[0].name.as_str(), "Health");
        assert_eq!(rows[0].value.as_str(), "Health");
        assert_eq!(rows[1].kind.as_str(), "Script");
        assert_eq!(rows[1].name.as_str(), "RealBehavior");
        assert_eq!(rows[1].path.as_str(), "Game.RealBehavior");
        assert_eq!(rows[1].value.as_str(), "Game.RealBehavior");
        assert_eq!(
            component_picker_message(&snapshot),
            "No attachable components"
        );
    }

    #[test]
    fn component_options_use_locked_inspector_target_not_active_selection() {
        let mut active = node("active", "Active", None, 1);
        active
            .components
            .insert("Health".to_string(), toml::Value::Table(toml::Table::new()));
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![node("locked", "Locked", None, 0), active]);
        state.select_node("locked");
        state.set_inspector_locked(true);
        state.select_node("active");

        let mut descriptor = ComponentDescriptor::new(
            acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
            "Health",
            "Health",
            ComponentCategory::Core,
            acacia_api_desc::ComponentClassification::authoring(),
            acacia_api_desc::ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(acacia_api_desc::FieldDescriptor::new(
                "value",
                "Value",
                acacia_api_desc::FieldType::F32,
            ));
        let mut manifest = acacia_api_desc::DescriptorManifest::new();
        manifest.components.push(descriptor);
        state.set_component_manifest(manifest);

        let snapshot = state.snapshot();
        let rows = component_options(&snapshot, "");

        assert_eq!(snapshot.selected_node_id, "active");
        assert_eq!(snapshot.inspector_target_id, "locked");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name.as_str(), "Health");
    }

    #[test]
    fn component_picker_message_surfaces_manifest_errors_when_no_components_exist() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![node("node-1", "Player", None, 0)]);
        state.select_node("node-1");
        state.set_script_behavior_manifest(
            Vec::new(),
            Some("compiled script manifest was not found".to_string()),
        );
        let snapshot = state.snapshot();

        assert!(component_options(&snapshot, "").is_empty());
        assert_eq!(
            component_picker_message(&snapshot),
            "compiled script manifest was not found"
        );
    }

    #[test]
    fn section_header_row_marks_kind_rollup_and_fold() {
        let section = InspectorSection {
            title: "Health".to_string(),
            component: "Health".to_string(),
            fold_key: "Health".to_string(),
            kind: SectionKind::Component,
            fields: Vec::new(),
            is_modified: true,
            is_removable: true,
            enabled: true,
            collapsed: true,
        };
        let row = section_header_row(&section);
        assert_eq!(row.editor_kind.as_str(), "section-header");
        assert_eq!(row.group.as_str(), "Health");
        // field-key carries the fold key the toggle callback reports.
        assert_eq!(row.field_key.as_str(), "Health");
        assert!(row.is_modified);
        assert!(row.collapsed);
        assert!(row.is_removable);
        assert!(!row.script);

        let script_section = InspectorSection {
            title: "PlayerController".to_string(),
            component: "PlayerController".to_string(),
            fold_key: "script:PlayerController".to_string(),
            kind: SectionKind::Script,
            fields: Vec::new(),
            is_modified: false,
            is_removable: true,
            enabled: false,
            collapsed: false,
        };
        let row = section_header_row(&script_section);
        assert!(row.script);
        assert!(!row.enabled);
        assert_eq!(row.group.as_str(), "PlayerController");
    }

    #[test]
    fn inspector_section_rows_omits_internal_node_fields() {
        let mut internal = InspectorField::new("Node", "Id", "node-1");
        internal.field_key = "id".to_string();

        let visible = ref_field("text", "0, 0, 0");
        let section = InspectorSection {
            title: "Transform".to_string(),
            component: String::new(),
            fold_key: "transform".to_string(),
            kind: SectionKind::Transform,
            fields: vec![internal, visible],
            is_modified: false,
            is_removable: false,
            enabled: true,
            collapsed: false,
        };

        let rows = inspector_section_rows(&section, &options(&[], &[]));

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].editor_kind.as_str(), "section-header");
        assert_eq!(rows[1].group.as_str(), "TypedSample");
        assert_eq!(rows[1].name.as_str(), "Field");
    }

    #[test]
    fn material_section_rows_reach_the_bridge_editable_and_unprefixed() {
        // The asset inspector emits an editable "Material" section whose rows
        // carry the raw TOML key in `field_key` and an empty `component`. Every
        // editor kind the material schema produces (color, text, vec2, asset,
        // bool) must survive the sink as an editable row with the field key
        // passed through verbatim and no component prefix, so the shell routes
        // each widget's commit to `set_asset_field` for an asset target.
        let section = InspectorSection {
            title: "Material".to_string(),
            component: String::new(),
            fold_key: "material".to_string(),
            kind: SectionKind::Component,
            fields: vec![
                material_field("Base Color", "base_color", "1, 1, 1, 1", "color"),
                material_field("Metallic", "metallic", "0.5", "text"),
                material_field("Tiling", "tiling", "1, 1", "vec2"),
                material_field("Alpha Mode", "alpha_mode", "Opaque", "text"),
                material_field("Albedo Texture", "albedo_texture", "tex-uuid", "asset"),
                material_field("Double Sided", "double_sided", "false", "bool"),
            ],
            is_modified: false,
            is_removable: false,
            enabled: true,
            collapsed: false,
        };

        let rows = inspector_section_rows(&section, &options(&[], &[]));

        // Section header plus one row per field (base_color folds into a single
        // packed rgba row, so the six fields yield six value rows).
        assert_eq!(rows[0].editor_kind.as_str(), "section-header");
        let value_rows = &rows[1..];
        assert_eq!(value_rows.len(), 6);

        for row in value_rows {
            assert!(
                row.editable,
                "material row {} must reach the UI editable",
                row.field_key
            );
            assert_eq!(
                row.component.as_str(),
                "",
                "material row {} must carry no component so the asset-edit callback fires",
                row.field_key
            );
            assert_eq!(row.group.as_str(), "Material");
            assert!(!row.script);
        }

        // The raw TOML key is forwarded unchanged on every row (no group prefix);
        // the color field's key survives the rgba fold.
        let key_of = |field_key: &str| {
            value_rows
                .iter()
                .find(|row| row.field_key.as_str() == field_key)
                .unwrap_or_else(|| panic!("missing material row for {field_key}"))
        };
        let base_color = key_of("base_color");
        // A standalone color field rewrites to a packed rgba row (all channels
        // share the one key), which the shell dispatches as a single value edit.
        assert_eq!(base_color.editor_kind.as_str(), "rgba");
        assert_eq!(base_color.field_key_x.as_str(), "base_color");
        assert_eq!(base_color.field_key_w.as_str(), "base_color");
        assert_eq!(key_of("metallic").editor_kind.as_str(), "text");
        assert_eq!(key_of("tiling").editor_kind.as_str(), "vec2");
        assert_eq!(key_of("alpha_mode").editor_kind.as_str(), "text");
        assert_eq!(key_of("albedo_texture").editor_kind.as_str(), "asset");
        assert_eq!(key_of("double_sided").editor_kind.as_str(), "bool");
    }

    #[test]
    fn project_settings_rows_reach_the_bridge_editable_with_qualified_keys() {
        // Selecting the project-settings target makes editor-core emit one
        // inspector section per injected category, each row category-qualified in
        // `field_key` (`<category>/<field>`) with an empty `component`. The sink
        // must surface every settings widget kind (vec3, float/text, bool, enum)
        // as an editable row whose qualified key passes through verbatim and whose
        // empty component does not promote it to a node/component edit — so the
        // shell routes each commit to `edit-project-setting` for the
        // project-settings target.
        use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
        use acacia_editor::settings_fields::SettingsCategory;

        let field = |key: &str, label: &str, field_type: SettingsFieldType| SettingsFieldDef {
            key: key.to_string(),
            label: label.to_string(),
            field_type,
            tooltip: None,
            range: None,
            variants: None,
        };
        let enum_field = SettingsFieldDef {
            variants: Some(vec!["Opaque".to_string(), "Blend".to_string()]),
            ..field("alpha_mode", "Alpha Mode", SettingsFieldType::Enum)
        };
        let schema = SettingsSchema {
            sections: vec![SettingsSection {
                title: "Simulation".to_string(),
                fields: vec![
                    field("gravity", "Gravity", SettingsFieldType::Vec3),
                    field("fixed_timestep", "Fixed Timestep", SettingsFieldType::Float),
                    field("ccd_enabled", "CCD Enabled", SettingsFieldType::Bool),
                    enum_field,
                ],
            }],
        };

        let mut state = acacia_editor::state::EditorState::default();
        state.set_settings_categories(vec![SettingsCategory::new("physics", "Physics", schema)]);
        state.select_project_settings();
        let snapshot = state.snapshot();
        assert_eq!(snapshot.inspector_target_type, "project-settings");

        let options = InspectorOptions::from_snapshot(&snapshot);
        let rows = snapshot
            .inspector_sections
            .iter()
            .flat_map(|section| inspector_section_rows(section, &options))
            .collect::<Vec<_>>();

        // The section header carries the category label, deliberately not "Asset"
        // (which would trip the auto-promote guard).
        let header = rows
            .iter()
            .find(|row| row.editor_kind.as_str() == "section-header")
            .expect("a settings section header row");
        assert_eq!(header.group.as_str(), "Physics");

        let value_rows: Vec<_> = rows
            .iter()
            .filter(|row| row.editor_kind.as_str() != "section-header")
            .collect();
        for row in &value_rows {
            assert!(
                row.editable,
                "settings row {} must reach the UI editable",
                row.field_key
            );
            assert_eq!(
                row.component.as_str(),
                "",
                "settings row {} must carry no component",
                row.field_key
            );
            assert!(
                !row.script,
                "settings row {} must not be a script row",
                row.field_key
            );
            assert!(
                row.field_key.as_str().starts_with("physics/"),
                "settings row field_key must be category-qualified, got {}",
                row.field_key
            );
        }

        let key_of = |field_key: &str| {
            value_rows
                .iter()
                .find(|row| row.field_key.as_str() == field_key)
                .unwrap_or_else(|| panic!("missing settings row for {field_key}"))
        };
        assert_eq!(key_of("physics/gravity").editor_kind.as_str(), "vec3");
        assert_eq!(
            key_of("physics/fixed_timestep").editor_kind.as_str(),
            "text"
        );
        assert_eq!(key_of("physics/ccd_enabled").editor_kind.as_str(), "bool");
        assert_eq!(key_of("physics/alpha_mode").editor_kind.as_str(), "enum");
    }

    #[test]
    fn selected_plain_node_flattens_visible_transform_rows() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![node("node-1", "Player", None, 0)]);
        state.select_node("node-1");
        let snapshot = state.snapshot();
        let options = InspectorOptions::from_snapshot(&snapshot);

        let rows = snapshot
            .inspector_sections
            .iter()
            .flat_map(|section| inspector_section_rows(section, &options))
            .collect::<Vec<_>>();
        let labels = rows
            .iter()
            .map(|row| {
                if row.editor_kind.as_str() == "section-header" {
                    row.group.as_str().to_string()
                } else {
                    row.name.as_str().to_string()
                }
            })
            .collect::<Vec<_>>();

        assert_eq!(
            labels,
            vec![
                "Transform".to_string(),
                "Position".to_string(),
                "Rotation".to_string(),
                "Scale".to_string(),
            ],
            "plain selected nodes must show Transform fields, not just folded section headers",
        );
        assert!(rows.iter().any(|row| row.field_key.as_str() == "position"));
        assert!(rows.iter().any(|row| row.field_key.as_str() == "rotation"));
        assert!(rows.iter().any(|row| row.field_key.as_str() == "scale"));
    }

    #[test]
    fn debug_inspector_mode_includes_internal_node_section() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![node("node-1", "Player", None, 0)]);
        state.select_node("node-1");
        let normal = state.snapshot();
        let options = InspectorOptions::from_snapshot(&normal);
        let normal_labels = normal
            .inspector_sections
            .iter()
            .flat_map(|section| inspector_section_rows_for_mode(section, &options, false))
            .map(|row| row.group.as_str().to_string())
            .collect::<Vec<_>>();
        assert!(!normal_labels.iter().any(|label| label == "Node"));

        state.set_inspector_debug(true);
        let debug = state.snapshot();
        let options = InspectorOptions::from_snapshot(&debug);
        let debug_labels = debug
            .inspector_sections
            .iter()
            .flat_map(|section| inspector_section_rows_for_mode(section, &options, true))
            .map(|row| {
                if row.editor_kind.as_str() == "section-header" {
                    row.group.as_str().to_string()
                } else {
                    row.name.as_str().to_string()
                }
            })
            .collect::<Vec<_>>();

        assert!(debug_labels.iter().any(|label| label == "Node"));
        assert!(debug_labels.iter().any(|label| label == "Id"));
        assert!(debug_labels.iter().any(|label| label == "Parent"));
        assert!(debug_labels.iter().any(|label| label == "Order"));
    }

    #[test]
    fn overridden_field_row_carries_revert_value() {
        let mut field = ref_field("text", "50");
        field.is_overridden = true;
        field.revert_value = Some("100".to_string());
        let row = inspector_row(&field, &options(&[], &[]));
        assert!(row.is_overridden);
        assert_eq!(row.revert_value.as_str(), "100");
    }

    #[test]
    fn plain_field_row_is_not_overridden() {
        let row = inspector_row(&ref_field("text", "1"), &options(&[], &[]));
        assert!(!row.is_overridden);
        assert_eq!(row.revert_value.as_str(), "");
        assert_eq!(row.selected_index, -1);
    }

    #[test]
    fn enum_row_carries_selected_variant_index() {
        let mut field = ref_field("enum", "Smooth");
        field.enum_variants = vec!["Linear".to_string(), "Smooth".to_string()];
        let row = inspector_row(&field, &options(&[], &[]));

        assert_eq!(row.selected_index, 1);
    }

    #[test]
    fn plain_field_row_is_not_an_array_element() {
        // Non-array rows carry the sentinel -1 so the shell renders no structure
        // buttons; the rgba/section-header rows must too.
        let row = inspector_row(&ref_field("text", "1"), &options(&[], &[]));
        assert_eq!(row.array_index, -1);
    }

    #[test]
    fn array_element_row_passes_index_through() {
        // An expanded element row carries its 0-based index so the shell can wire
        // the move/remove buttons to the right slot.
        let mut field = ref_field("vec3", "1, 2, 3");
        field.name = "[2]".to_string();
        field.field_key = "waypoints[2]".to_string();
        field.array_index = 2;
        let row = inspector_row(&field, &options(&[], &[]));
        assert_eq!(row.array_index, 2);
        assert_eq!(row.field_key.as_str(), "waypoints[2]");
        assert_eq!(row.editor_kind.as_str(), "vec3");
    }

    #[test]
    fn array_header_row_reaches_the_ui_unfiltered() {
        // The "array-header" kind is unknown to the sink's per-kind rewrites; it
        // must pass through verbatim (with -1 index and the count as value) so the
        // shell's array-header branch can render it.
        let mut field = ref_field("array-header", "3");
        field.name = "Waypoints".to_string();
        field.field_key = "waypoints".to_string();
        let row = inspector_row(&field, &options(&[], &[]));
        assert_eq!(row.editor_kind.as_str(), "array-header");
        assert_eq!(row.value.as_str(), "3");
        assert_eq!(row.field_key.as_str(), "waypoints");
        assert_eq!(row.array_index, -1);
        assert!(row.editable);
    }

    #[test]
    fn folder_row_labels_root_as_assets_and_marks_selection() {
        let root = FolderNode {
            path: String::new(),
            name: String::new(),
            depth: 0,
            asset_count: 3,
            has_children: true,
        };
        // The root's display name is substituted for the empty segment, and it is
        // selected when the browser is scoped to "".
        let row = folder_row(&root, "");
        assert_eq!(row.path.as_str(), "");
        assert_eq!(row.name.as_str(), "Assets");
        assert_eq!(row.asset_count, 3);
        assert!(row.selected);

        let child = FolderNode {
            path: "textures/ui".to_string(),
            name: "ui".to_string(),
            depth: 2,
            asset_count: 2,
            has_children: false,
        };
        // A nested folder keeps its own name and is selected only when it is the
        // scoped folder.
        let row = folder_row(&child, "textures/ui");
        assert_eq!(row.path.as_str(), "textures/ui");
        assert_eq!(row.name.as_str(), "ui");
        assert_eq!(row.depth, 2);
        assert!(row.selected);
        assert!(!folder_row(&child, "textures").selected);
    }

    #[test]
    fn selected_asset_fields_derives_strip_strings_including_joined_labels() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new("asset-1", "Hero", "Texture", "art/hero.png")
                .with_labels(vec!["enemy".to_string(), "boss".to_string()]),
            AssetEntry::new("asset-2", "Brick", "Texture", "art/brick.png"),
        ]);
        state.select_asset("asset-1");
        let snapshot = state.snapshot();

        let fields = selected_asset_fields(&snapshot);
        assert_eq!(fields.name, "Hero");
        assert_eq!(fields.kind, "Texture");
        assert_eq!(fields.path, "art/hero.png");
        // `with_labels` normalizes (sorts/dedupes); the strip joins with ", ".
        assert_eq!(fields.labels, "boss, enemy");
    }

    #[test]
    fn selected_asset_fields_are_empty_for_no_labels_and_no_selection() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "Brick",
            "Texture",
            "art/brick.png",
        )]);

        // A selected asset with no labels yields an empty labels string.
        state.select_asset("asset-1");
        let snapshot = state.snapshot();
        let fields = selected_asset_fields(&snapshot);
        assert_eq!(fields.name, "Brick");
        assert_eq!(fields.labels, "");

        // No selection yields all-empty fields.
        state.clear_selection();
        let snapshot = state.snapshot();
        let fields = selected_asset_fields(&snapshot);
        assert_eq!(fields.name, "");
        assert_eq!(fields.kind, "");
        assert_eq!(fields.path, "");
        assert_eq!(fields.state, "");
        assert_eq!(fields.labels, "");
    }

    fn names(assets: &[&AssetEntry]) -> Vec<String> {
        let mut names = assets.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn filtered_assets_empty_filter_is_folder_scoped_non_recursive() {
        let assets = vec![
            AssetEntry::new("a", "Hero", "Texture", "art/hero.png"),
            AssetEntry::new("b", "Brick", "Texture", "art/brick.png"),
            // Lives in a subfolder of "art"; must NOT appear with an empty filter.
            AssetEntry::new("c", "Button", "Texture", "art/ui/button.png"),
        ];

        // Empty and whitespace-only filters both keep the non-recursive grid.
        for filter in ["", "   "] {
            let rows = filtered_assets_in_folder(&assets, "art", filter);
            assert_eq!(names(&rows), vec!["Brick", "Hero"]);
        }
    }

    #[test]
    fn filtered_assets_non_empty_filter_is_recursive_and_case_insensitive() {
        let assets = vec![
            AssetEntry::new("a", "Hero", "Texture", "art/hero.png"),
            AssetEntry::new("b", "Brick", "Texture", "art/brick.png"),
            AssetEntry::new("c", "Button", "Texture", "art/ui/button.png"),
            // Outside the scoped folder subtree; never matched.
            AssetEntry::new("d", "Brush", "Texture", "tools/brush.png"),
        ];

        // Recurses into "art/ui" and matches case-insensitively on a substring.
        let rows = filtered_assets_in_folder(&assets, "art", "B");
        assert_eq!(names(&rows), vec!["Brick", "Button"]);

        // Different casing of the same needle yields the same matches.
        let rows = filtered_assets_in_folder(&assets, "art", "bUTTon");
        assert_eq!(names(&rows), vec!["Button"]);

        // No match yields an empty grid.
        assert!(filtered_assets_in_folder(&assets, "art", "zzz").is_empty());
    }

    #[test]
    fn parse_swatch_color_handles_rgba_rgb_and_invalid() {
        assert_eq!(
            parse_swatch_color("0.2, 0.4, 0.6, 1"),
            Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
        );
        assert_eq!(
            parse_swatch_color("0.2, 0.4, 0.6"),
            Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
        );
        let transparent = Color::from_argb_u8(0, 0, 0, 0);
        assert_eq!(parse_swatch_color(""), transparent);
        assert_eq!(parse_swatch_color("0.2, oops, 0.6"), transparent);
        assert_eq!(parse_swatch_color("0.1, 0.2"), transparent);
    }

    #[test]
    fn color_row_derives_swatch_and_keeps_raw_value() {
        let field = ref_field("color", "0.2, 0.4, 0.6, 1");
        let row = inspector_row(&field, &options(&[], &[]));

        assert_eq!(row.value.as_str(), "0.2, 0.4, 0.6, 1");
        assert_eq!(row.swatch_color, Color::from_argb_f32(1.0, 0.2, 0.4, 0.6));
        // Non-reference rows never carry a raw reference value.
        assert_eq!(row.raw_value.as_str(), "");
    }

    #[test]
    fn asset_row_resolves_label_and_carries_raw_value() {
        let assets = vec![
            AssetEntry::new("asset-1", "Hero", "Texture", "art/hero.png"),
            AssetEntry::new("asset-2", "Brick", "Texture", "art/brick.png"),
        ];
        let field = ref_field("asset", "asset-2");
        let row = inspector_row(&field, &options(&assets, &[]));

        // The inline slot shows the human label; `raw_value` carries the UUID the
        // searchable picker highlights.
        assert_eq!(row.value.as_str(), "Brick");
        assert_eq!(row.raw_value.as_str(), "asset-2");
    }

    #[test]
    fn asset_row_shows_none_for_unset_reference() {
        let assets = vec![AssetEntry::new(
            "asset-1",
            "Hero",
            "Texture",
            "art/hero.png",
        )];
        let field = ref_field("asset", "");
        let row = inspector_row(&field, &options(&assets, &[]));

        // An empty id is the unset state, not a dangling reference: it reads
        // "None" like the picker's clear entry instead of "missing:".
        assert_eq!(row.value.as_str(), "None");
        assert_eq!(row.raw_value.as_str(), "");
    }

    #[test]
    fn asset_row_marks_dangling_reference() {
        let assets = vec![AssetEntry::new(
            "asset-1",
            "Hero",
            "Texture",
            "art/hero.png",
        )];
        let field = ref_field("asset", "ghost-id");
        let row = inspector_row(&field, &options(&assets, &[]));

        assert!(
            row.value.as_str().starts_with("missing:"),
            "dangling asset id should surface as a missing marker, got {:?}",
            row.value.as_str()
        );
        // The raw (unresolved) id is still carried so the picker reflects the
        // dangling selection rather than silently showing "None".
        assert_eq!(row.raw_value.as_str(), "ghost-id");
    }

    #[test]
    fn asset_kind_icon_maps_known_kinds_to_heroicon_tokens() {
        // Registry type names and path-inferred kinds both resolve to a glyph,
        // normalized so spacing/case in "Node File" hits the same arm as "NodeFile".
        assert_eq!(asset_kind_icon("Data"), "circle-stack");
        assert_eq!(asset_kind_icon("acaciadata"), "circle-stack");
        assert_eq!(asset_kind_icon("Texture"), "photo");
        assert_eq!(asset_kind_icon("Sprite"), "photo");
        assert_eq!(asset_kind_icon("Image"), "photo");
        assert_eq!(asset_kind_icon("TextureAtlas"), "photo");
        assert_eq!(asset_kind_icon("Mesh"), "cube");
        assert_eq!(asset_kind_icon("Model"), "cube");
        assert_eq!(asset_kind_icon("AudioClip"), "musical-note");
        assert_eq!(asset_kind_icon("Audio"), "musical-note");
        assert_eq!(asset_kind_icon("AnimationClip2D"), "film");
        assert_eq!(asset_kind_icon("AnimationClip3D"), "film");
        assert_eq!(asset_kind_icon("Material"), "swatch");
        assert_eq!(asset_kind_icon("Node File"), "globe-alt");
        assert_eq!(asset_kind_icon("Node"), "globe-alt");
        assert_eq!(asset_kind_icon("Script"), "document-text");
        assert_eq!(asset_kind_icon("Tileset"), "map");
        assert_eq!(asset_kind_icon("TileData"), "map");
        assert_eq!(asset_kind_icon("UIDocument"), "rectangle-group");
    }

    #[test]
    fn asset_kind_icon_falls_back_to_document_for_unmatched_kinds() {
        // Text/binary assets, project/solution files, sub-asset kinds, and anything
        // without a fitting Heroicon all share the generic document glyph rather
        // than stretching a metaphor.
        for kind in [
            "TextAsset",
            "BinaryAsset",
            "Script Project",
            "Solution",
            "CompiledAnimationGraph",
            "MorphTargetData",
            "Totally Unknown",
            "",
        ] {
            assert_eq!(
                asset_kind_icon(kind),
                "document",
                "unmatched kind {kind:?} should fall back to document"
            );
        }
    }

    #[test]
    fn asset_row_carries_kind_icon_and_thumbnail_flag() {
        let thumbs = ThumbnailCache::default();
        // A non-image asset: no real preview, so the row shows its kind glyph.
        let data = AssetEntry::new("d1", "Goblin", "Data", "data/goblin.acaciadata");
        let data_row = asset_row(&data, "", &thumbs, "/unused");
        assert_eq!(data_row.icon.as_str(), "circle-stack");
        assert!(!data_row.has_thumbnail);

        // An image asset: a decoded preview exists, so the row keeps the thumbnail
        // and the per-kind glyph is suppressed by `has_thumbnail`.
        let texture = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
        let texture_row = asset_row(&texture, "", &thumbs, "/unused");
        assert_eq!(texture_row.icon.as_str(), "photo");
        assert!(texture_row.has_thumbnail);
    }

    #[test]
    fn asset_icon_keys_on_data_type_over_kind() {
        // Game data assets register under their concrete type name, which the
        // kind table cannot enumerate — the harvested data type must win.
        let typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData");
        assert_eq!(asset_icon(&typed), "circle-stack");

        let untyped = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
        assert_eq!(asset_icon(&untyped), "photo");
    }

    #[test]
    fn asset_data_type_label_collapses_self_typed_kind() {
        let self_typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData");
        assert_eq!(asset_data_type_label(&self_typed), "WeaponStatsData (Data)");

        let plain_kind = AssetEntry::new("d2", "axe", "Data", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData");
        assert_eq!(asset_data_type_label(&plain_kind), "WeaponStatsData (Data)");

        let non_data = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
        assert_eq!(asset_data_type_label(&non_data), "");
    }

    /// Collect the ids of the assets a kind filter keeps, for terse assertions.
    fn filtered_ids(assets: &[AssetEntry], asset_kind: &str) -> Vec<String> {
        filter_assets_by_kind(assets, asset_kind)
            .into_iter()
            .map(|asset| asset.id.clone())
            .collect()
    }

    #[test]
    fn texture_asset_ref_matches_texture_kind_via_alias() {
        // `AssetRef<TextureAsset>` (C# class name) must match registry "Texture".
        let assets = vec![
            AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
            AssetEntry::new("mesh", "Crate", "Mesh", "art/crate.obj"),
        ];
        assert_eq!(filtered_ids(&assets, "TextureAsset"), vec!["tex"]);
    }

    #[test]
    fn node_asset_ref_matches_node_file_kind_via_alias() {
        // `AssetRef<NodeAsset>` must match a path-inferred "Node File" (and the
        // importer's "Node"), but not a texture.
        let assets = vec![
            AssetEntry::new("scene", "Level", "Node File", "scenes/level.acacia"),
            AssetEntry::new("imported", "Prefab", "Node", "scenes/prefab.acacia"),
            AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
        ];
        assert_eq!(
            filtered_ids(&assets, "NodeAsset"),
            vec!["scene", "imported"]
        );
    }

    #[test]
    fn concrete_data_type_ref_matches_its_own_type_name() {
        // `AssetRef<WeaponStatsData>` matches a data asset registered under that
        // concrete type name, but not an unrelated data type.
        let assets = vec![
            AssetEntry::new("weapon", "Axe", "WeaponStatsData", "data/axe.acaciadata")
                .with_data_type_name("WeaponStatsData"),
            AssetEntry::new("dialog", "Intro", "DialogData", "data/intro.acaciadata")
                .with_data_type_name("DialogData"),
        ];
        assert_eq!(filtered_ids(&assets, "WeaponStatsData"), vec!["weapon"]);
    }

    #[test]
    fn acacia_data_ref_matches_all_data_assets() {
        // `AssetRef<AcaciaData>` is the base data reference: it accepts BOTH a
        // path-inferred "Data" asset and a concrete typed one (data_type_name set),
        // but not a non-data asset.
        let assets = vec![
            AssetEntry::new("plain", "Levels", "Data", "data/levels.acaciadata"),
            AssetEntry::new("typed", "Axe", "WeaponStatsData", "data/axe.acaciadata")
                .with_data_type_name("WeaponStatsData"),
            AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
        ];
        assert_eq!(filtered_ids(&assets, "AcaciaData"), vec!["plain", "typed"]);
    }

    #[test]
    fn entity_row_resolves_name_and_carries_raw_value() {
        let nodes = vec![
            node("node-1", "Camera", None, 0),
            node("node-2", "Light", None, 1),
        ];
        let field = ref_field("node", "node-2");
        let row = inspector_row(&field, &options(&[], &nodes));

        assert_eq!(row.value.as_str(), "Light");
        assert_eq!(row.raw_value.as_str(), "node-2");
    }

    #[test]
    fn entity_row_marks_dangling_reference() {
        let nodes = vec![node("node-1", "Camera", None, 0)];
        let field = ref_field("node", "ghost-id");
        let row = inspector_row(&field, &options(&[], &nodes));

        assert!(
            row.value.as_str().starts_with("missing:"),
            "dangling node id should surface as a missing marker, got {:?}",
            row.value.as_str()
        );
        assert_eq!(row.raw_value.as_str(), "ghost-id");
    }

    #[test]
    fn reference_options_switch_source_list_on_kind() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![
            node("node-1", "Camera", None, 0),
            node("node-2", "Light", None, 1),
        ]);
        state.set_assets(vec![AssetEntry::new(
            "asset-1",
            "Hero",
            "Texture",
            "art/hero.png",
        )]);
        let snapshot = state.snapshot();

        // "asset" with no expected kind and an empty filter -> the folder tree:
        // a folder branch row followed by its asset leaf (after the leading None).
        // Depth mirrors the asset-browser convention: the implicit root is 0, so a
        // top-level folder ("art") sits at depth 1 and its direct assets at depth 2.
        assert_eq!(
            ref_option_tree(&reference_options(
                &snapshot,
                "asset",
                "",
                "",
                &no_collapsed()
            )),
            vec![
                ("None".to_string(), String::new(), 0, false),
                ("art".to_string(), "art".to_string(), 1, true),
                ("Hero".to_string(), "asset-1".to_string(), 2, false),
            ]
        );
        // "node" -> the node tree (depth-annotated), after the leading None.
        assert_eq!(
            ref_option_tree(&reference_options(
                &snapshot,
                "node",
                "",
                "",
                &HashSet::new()
            )),
            vec![
                ("None".to_string(), String::new(), 0, false),
                ("Camera".to_string(), "node-1".to_string(), 0, false),
                ("Light".to_string(), "node-2".to_string(), 0, false),
            ]
        );
        // An unknown kind yields only the None row, so the picker can still clear.
        assert_eq!(
            ref_option_pairs(&reference_options(&snapshot, "", "", "", &HashSet::new())),
            vec![("None".to_string(), String::new())]
        );
    }

    #[test]
    fn reference_options_filter_is_case_insensitive_substring_and_keeps_none() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![
            node("node-1", "Camera", None, 0),
            node("node-2", "Light", None, 1),
        ]);
        let snapshot = state.snapshot();

        // The None row is always present; the filter matches the label, ignoring
        // case, as a substring. A filtered node picker flattens to depth-0 leaves.
        assert_eq!(
            ref_option_pairs(&reference_options(
                &snapshot,
                "node",
                "",
                "lig",
                &HashSet::new()
            )),
            vec![
                ("None".to_string(), String::new()),
                ("Light".to_string(), "node-2".to_string()),
            ]
        );
        assert_eq!(
            ref_option_pairs(&reference_options(
                &snapshot,
                "node",
                "",
                "CAM",
                &HashSet::new()
            )),
            vec![
                ("None".to_string(), String::new()),
                ("Camera".to_string(), "node-1".to_string()),
            ]
        );
        // A filter that matches nothing still leaves the None row to clear with.
        assert_eq!(
            ref_option_pairs(&reference_options(
                &snapshot,
                "node",
                "",
                "zzz",
                &HashSet::new()
            )),
            vec![("None".to_string(), String::new())]
        );
    }

    #[test]
    fn reference_options_filter_assets_by_expected_kind() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new("tex-1", "Hero", "Texture", "art/hero.png"),
            AssetEntry::new("mat-1", "Brick", "Material", "art/brick.acacia-material"),
            AssetEntry::new("tex-2", "Sky", "Texture", "art/sky.png"),
        ]);
        let snapshot = state.snapshot();

        // A "Texture" field lists only the two textures, in name order; the
        // material is hidden.
        let texture = reference_options(&snapshot, "asset", "Texture", "", &no_collapsed());
        let texture_leaves: Vec<String> = texture
            .iter()
            .filter(|row| !row.is_folder && !row.value.is_empty())
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(
            texture_leaves,
            vec!["tex-1".to_string(), "tex-2".to_string()]
        );

        // No expected kind -> every asset (the material reappears), in name order.
        let any = reference_options(&snapshot, "asset", "", "", &no_collapsed());
        let any_leaves: Vec<String> = any
            .iter()
            .filter(|row| !row.is_folder && !row.value.is_empty())
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(
            any_leaves,
            vec![
                "mat-1".to_string(),
                "tex-1".to_string(),
                "tex-2".to_string()
            ]
        );
    }

    #[test]
    fn reference_options_kind_filter_falls_back_when_nothing_matches() {
        // The descriptor names a kind no asset in the project carries (a type-name
        // / registered-kind mismatch). Rather than show an empty picker, every
        // asset is listed so a stored reference can still be re-picked.
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![AssetEntry::new(
            "mesh-1",
            "Cube",
            "Mesh",
            "meshes/cube.mesh",
        )]);
        let snapshot = state.snapshot();

        let rows = reference_options(&snapshot, "asset", "AnimationClip", "", &no_collapsed());
        let leaf_values: Vec<String> = rows
            .iter()
            .filter(|row| !row.is_folder && !row.value.is_empty())
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(leaf_values, vec!["mesh-1".to_string()]);
    }

    #[test]
    fn reference_options_data_kind_alias_matches() {
        // The descriptor's "AcaciaData" type name aliases the path-inferred
        // "Data" asset kind, so a Data asset shows for an AcaciaData field.
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new("data-1", "Levels", "Data", "data/levels.acaciadata"),
            AssetEntry::new("tex-1", "Hero", "Texture", "art/hero.png"),
        ]);
        let snapshot = state.snapshot();

        let rows = reference_options(&snapshot, "asset", "AcaciaData", "", &no_collapsed());
        let leaf_values: Vec<String> = rows
            .iter()
            .filter(|row| !row.is_folder && !row.value.is_empty())
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(leaf_values, vec!["data-1".to_string()]);
    }

    #[test]
    fn reference_options_prune_empty_folders_and_honor_collapse() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new("tex-1", "Hero", "Texture", "art/sprites/hero.png"),
            AssetEntry::new(
                "mat-1",
                "Brick",
                "Material",
                "art/mats/brick.acacia-material",
            ),
        ]);
        let snapshot = state.snapshot();

        // For a Texture field, only `art/sprites` holds a candidate; `art/mats`
        // (material-only) is pruned from the tree entirely.
        let full = reference_options(&snapshot, "asset", "Texture", "", &no_collapsed());
        let folder_paths: Vec<String> = full
            .iter()
            .filter(|row| row.is_folder)
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(
            folder_paths,
            vec!["art".to_string(), "art/sprites".to_string()],
            "the material-only folder is pruned for a texture field"
        );

        // Collapsing `art/sprites` hides its asset leaf (and the leaf only — the
        // branch row itself stays so it can be re-expanded).
        let mut collapsed = HashSet::new();
        collapsed.insert("art/sprites".to_string());
        let collapsed_rows = reference_options(&snapshot, "asset", "Texture", "", &collapsed);
        assert!(
            collapsed_rows
                .iter()
                .all(|row| row.value.as_str() != "tex-1"),
            "a collapsed folder must not list its assets"
        );
        assert!(
            collapsed_rows
                .iter()
                .any(|row| row.is_folder && row.value.as_str() == "art/sprites"),
            "the collapsed folder's own branch row stays visible"
        );
    }

    #[test]
    fn reference_options_group_subassets_under_their_owning_file_branch() {
        // The BrowserQuest shape: a SpriteRenderer2D "Sprite" field whose only
        // candidates are sub-assets packed in `.png` sheets (path `<file>#<name>`).
        // The unsearched tree must not be empty: each sheet renders as a
        // collapsible file branch in its real folder, with its sprites as leaves.
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new(
                "spr-1",
                "idle_0",
                "Sprite",
                "sprites/clotharmor.png#sprite/idle_0",
            ),
            AssetEntry::new(
                "spr-2",
                "idle_down_0",
                "Sprite",
                "sprites/agent.png#sprite/idle_down_0",
            ),
            AssetEntry::new(
                "spr-3",
                "idle_right_0",
                "Sprite",
                "sprites/agent.png#sprite/idle_right_0",
            ),
        ]);
        let snapshot = state.snapshot();

        let rows = reference_options(&snapshot, "asset", "Sprite", "", &no_collapsed());
        // The folder, two file branches (sorted by file name: agent before
        // clotharmor), and every sprite leaf — never just the lone None row.
        assert_eq!(
            ref_option_tree(&rows),
            vec![
                ("None".to_string(), String::new(), 0, false),
                ("sprites".to_string(), "sprites".to_string(), 1, true),
                (
                    "agent.png".to_string(),
                    "sprites/agent.png".to_string(),
                    2,
                    true
                ),
                ("idle_down_0".to_string(), "spr-2".to_string(), 3, false),
                ("idle_right_0".to_string(), "spr-3".to_string(), 3, false),
                (
                    "clotharmor.png".to_string(),
                    "sprites/clotharmor.png".to_string(),
                    2,
                    true,
                ),
                ("idle_0".to_string(), "spr-1".to_string(), 3, false),
            ],
            "sub-assets group under a collapsible file branch in their real folder"
        );
        // A chosen sub-asset leaf commits the same raw value (the asset id) the
        // flat search path commits, so picking from either source agrees.
        let searched =
            reference_options(&snapshot, "asset", "Sprite", "idle_down", &no_collapsed());
        let searched_value = searched
            .iter()
            .find(|row| !row.is_folder && !row.value.is_empty())
            .map(|row| row.value.to_string());
        assert_eq!(searched_value, Some("spr-2".to_string()));
    }

    #[test]
    fn reference_options_collapse_file_branch_hides_only_its_subassets() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            AssetEntry::new(
                "spr-1",
                "idle_down_0",
                "Sprite",
                "sprites/agent.png#sprite/idle_down_0",
            ),
            AssetEntry::new(
                "spr-2",
                "idle_0",
                "Sprite",
                "sprites/clotharmor.png#sprite/idle_0",
            ),
        ]);
        let snapshot = state.snapshot();

        // Collapsing one sheet hides its sprite leaves only; the branch row stays
        // (so it can be re-expanded) and the sibling sheet is untouched.
        let mut collapsed = HashSet::new();
        collapsed.insert("sprites/agent.png".to_string());
        let rows = reference_options(&snapshot, "asset", "Sprite", "", &collapsed);
        assert!(
            rows.iter().all(|row| row.value.as_str() != "spr-1"),
            "a collapsed file branch must not list its sub-assets"
        );
        assert!(
            rows.iter().any(|row| row.is_folder
                && row.value.as_str() == "sprites/agent.png"
                && !row.expanded),
            "the collapsed file branch's own row stays, marked not-expanded"
        );
        assert!(
            rows.iter().any(|row| row.value.as_str() == "spr-2"),
            "the sibling sheet's sub-assets remain visible"
        );

        // Collapsing the containing folder hides every file branch and leaf under
        // it, while the folder row itself stays.
        let mut folder_collapsed = HashSet::new();
        folder_collapsed.insert("sprites".to_string());
        let folder_rows = reference_options(&snapshot, "asset", "Sprite", "", &folder_collapsed);
        assert!(
            folder_rows
                .iter()
                .all(|row| !row.value.as_str().contains(".png")),
            "a collapsed folder hides its file branches"
        );
        assert!(
            folder_rows
                .iter()
                .any(|row| row.is_folder && row.value.as_str() == "sprites"),
            "the collapsed folder's own row stays"
        );
    }

    #[test]
    fn reference_options_keep_folders_with_only_subasset_descendants() {
        // A folder reachable only through sub-assets (no top-level candidate of the
        // expected kind lives in it) must survive pruning, since its file branches
        // hold valid candidates.
        let mut state = acacia_editor::state::EditorState::default();
        state.set_assets(vec![
            // A nested folder whose only Sprite candidates are sub-assets.
            AssetEntry::new(
                "spr-1",
                "tile_0",
                "Sprite",
                "art/tiles/sheet.png#sprite/tile_0",
            ),
            // An unrelated material-only folder, which must still be pruned.
            AssetEntry::new(
                "mat-1",
                "Brick",
                "Material",
                "art/mats/brick.acacia-material",
            ),
        ]);
        let snapshot = state.snapshot();

        let rows = reference_options(&snapshot, "asset", "Sprite", "", &no_collapsed());
        let folder_paths: Vec<String> = rows
            .iter()
            .filter(|row| row.is_folder && !row.value.as_str().contains(".png"))
            .map(|row| row.value.to_string())
            .collect();
        assert_eq!(
            folder_paths,
            vec!["art".to_string(), "art/tiles".to_string()],
            "the sub-asset-only folder chain survives; the material-only folder is pruned"
        );
        assert!(
            rows.iter().any(|row| row.value.as_str() == "spr-1"),
            "the sub-asset under the kept folder is selectable"
        );
    }

    #[test]
    fn reference_options_node_tree_is_depth_annotated() {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_scene_nodes(vec![
            node("root", "Root", None, 0),
            node("child", "Child", Some("root"), 0),
            node("grandchild", "Grandchild", Some("child"), 0),
        ]);
        let snapshot = state.snapshot();

        let rows = reference_options(&snapshot, "node", "", "", &HashSet::new());
        assert_eq!(
            ref_option_tree(&rows),
            vec![
                ("None".to_string(), String::new(), 0, false),
                ("Root".to_string(), "root".to_string(), 0, false),
                ("Child".to_string(), "child".to_string(), 1, false),
                ("Grandchild".to_string(), "grandchild".to_string(), 2, false),
            ],
            "the node picker mirrors the world hierarchy's indentation"
        );
    }

    #[test]
    fn script_field_sets_script_flag_on_row() {
        let mut field = ref_field("text", "3");
        field.is_script = true;
        let row = inspector_row(&field, &options(&[], &[]));

        assert!(row.script);
        assert_eq!(row.editor_kind.as_str(), "text");
        assert_eq!(row.value.as_str(), "3");
    }

    #[test]
    fn component_field_leaves_script_flag_clear_on_row() {
        let field = ref_field("text", "3");
        let row = inspector_row(&field, &options(&[], &[]));

        assert!(!row.script);
    }

    #[test]
    fn flatten_is_pre_order_depth_annotated_and_order_respecting() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node("child-b", "ChildB", Some("root"), 1),
            node("child-a", "ChildA", Some("root"), 0),
            node("grandchild", "Grandchild", Some("child-b"), 0),
        ];

        let rows = flatten_hierarchy(&nodes, "", &HashSet::new(), &HashSet::new(), "");

        let observed = rows
            .iter()
            .map(|row| (row.id.as_str().to_string(), row.depth))
            .collect::<Vec<_>>();
        assert_eq!(
            observed,
            vec![
                ("root".to_string(), 0),
                ("child-a".to_string(), 1),
                ("child-b".to_string(), 1),
                ("grandchild".to_string(), 2),
            ],
            "expected pre-order traversal with siblings sorted by order and correct depths"
        );
        // Index mirrors visible position; has-children is set on the branch nodes.
        assert_eq!(
            rows.iter().map(|row| row.index).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        let has_children = rows
            .iter()
            .filter(|row| row.has_children)
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            has_children,
            vec!["root".to_string(), "child-b".to_string()]
        );
    }

    #[test]
    fn flatten_marks_selected_node() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node("child", "Child", Some("root"), 0),
        ];

        let rows = flatten_hierarchy(&nodes, "child", &HashSet::new(), &HashSet::new(), "");

        let selected = rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(selected, vec!["child".to_string()]);
    }

    #[test]
    fn flatten_skips_collapsed_subtrees() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node("branch", "Branch", Some("root"), 0),
            node("leaf", "Leaf", Some("branch"), 0),
        ];
        let collapsed = HashSet::from(["branch".to_string()]);

        let rows = flatten_hierarchy(&nodes, "", &collapsed, &HashSet::new(), "");

        let ids = rows
            .iter()
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["root".to_string(), "branch".to_string()]);
        let branch = rows.iter().find(|row| row.id.as_str() == "branch").unwrap();
        assert!(
            branch.has_children,
            "a collapsed node still reports it has children"
        );
        assert!(
            !branch.expanded,
            "the collapsed node is marked not-expanded"
        );
    }

    #[test]
    fn flatten_multi_selection_highlights_set_when_active_is_a_member() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node("a", "A", Some("root"), 0),
            node("b", "B", Some("root"), 1),
        ];
        let selected = HashSet::from(["a".to_string(), "b".to_string()]);

        // Active node `a` is in the set, so both members highlight.
        let rows = flatten_hierarchy(&nodes, "a", &HashSet::new(), &selected, "");
        let highlighted = rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(highlighted, vec!["a".to_string(), "b".to_string()]);

        // A stale set whose members exclude the active node is ignored; only the
        // active node highlights.
        let rows = flatten_hierarchy(&nodes, "root", &HashSet::new(), &selected, "");
        let highlighted = rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(highlighted, vec!["root".to_string()]);
    }

    #[test]
    fn flatten_filter_matches_name_and_scripts_as_flat_list() {
        let nodes = vec![
            SceneNode::new("root", "Root")
                .with_parent_id(None)
                .with_order(0),
            node_with_scripts("cam", "MainCamera", Some("root"), 0, &["CameraDriver"]),
            node_with_scripts("light", "KeyLight", Some("root"), 1, &["LightRig"]),
        ];

        // Name substring (case-insensitive), flattened to depth 0.
        let rows = flatten_hierarchy(&nodes, "", &HashSet::new(), &HashSet::new(), "cam");
        let ids = rows
            .iter()
            .map(|row| (row.id.as_str().to_string(), row.depth))
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![("cam".to_string(), 0)]);

        // `s:` prefix matches attached script names.
        let rows = flatten_hierarchy(&nodes, "", &HashSet::new(), &HashSet::new(), "s:light");
        let ids = rows
            .iter()
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["light".to_string()]);
    }

    #[test]
    fn flatten_filter_matches_scripts_and_reports_script_count() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node_with_scripts(
                "scripted",
                "ControllerHost",
                Some("root"),
                0,
                &["PlayerController", "InventoryView"],
            ),
            node("plain", "Plain", Some("root"), 1),
        ];

        let rows = flatten_hierarchy(&nodes, "", &HashSet::new(), &HashSet::new(), "s:player");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id.as_str(), "scripted");
        assert_eq!(rows[0].script_count, 2);

        let rows = flatten_hierarchy(&nodes, "", &HashSet::new(), &HashSet::new(), "inventory");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id.as_str(), "scripted");
        assert_eq!(rows[0].script_count, 2);
    }

    #[test]
    fn flatten_filter_still_honors_multi_selection_highlight() {
        let nodes = vec![
            node("root", "Root", None, 0),
            node("ax", "Alpha", Some("root"), 0),
            node("ay", "Alphabet", Some("root"), 1),
        ];
        let selected = HashSet::from(["ax".to_string(), "ay".to_string()]);

        // Filter narrows to the two "alpha*" matches; the multi-selection set is
        // honored within the filtered flat list when active is a member.
        let rows = flatten_hierarchy(&nodes, "ax", &HashSet::new(), &selected, "alpha");
        let highlighted = rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id.as_str().to_string())
            .collect::<Vec<_>>();
        assert_eq!(highlighted, vec!["ax".to_string(), "ay".to_string()]);
    }

    // --- Profiler row builders ---

    use acacia_profiler::{PhaseTimings, SpanRecord, SystemTiming};
    use std::time::Duration;

    fn phases(update_us: f64, render_us: f64) -> PhaseTimings {
        PhaseTimings {
            early_update: Duration::ZERO,
            fixed_update: Duration::ZERO,
            update: Duration::from_secs_f64(update_us / 1_000_000.0),
            late_update: Duration::ZERO,
            pre_render: Duration::ZERO,
            render: Duration::from_secs_f64(render_us / 1_000_000.0),
            post_render: Duration::ZERO,
            fixed_update_iterations: 0,
        }
    }

    fn detail() -> FrameDetail {
        FrameDetail {
            frame_number: 42,
            total_us: 16_000.0,
            phases: phases(4000.0, 10000.0),
            systems: vec![
                SystemTiming {
                    name: "movement".into(),
                    phase: "Update".into(),
                    duration_us: 1500.0,
                    thread_index: 0,
                },
                SystemTiming {
                    name: "render_prep".into(),
                    phase: "PreRender".into(),
                    duration_us: 3000.0,
                    thread_index: 0,
                },
            ],
            spans: vec![
                SpanRecord {
                    name: "ai".into(),
                    start_us: 0.0,
                    duration_us: 900.0,
                    depth: 0,
                    thread_id: 0,
                },
                SpanRecord {
                    name: "pathfind".into(),
                    start_us: 0.0,
                    duration_us: 400.0,
                    depth: 1,
                    thread_id: 0,
                },
            ],
            gpu_passes: vec![],
        }
    }

    #[test]
    fn frame_summary_rows_normalize_mark_budget_and_selection() {
        let summaries = vec![
            FrameSummary {
                frame_number: 1,
                total_us: 8_000.0,
            },
            FrameSummary {
                frame_number: 2,
                total_us: 20_000.0,
            },
        ];
        let rows = frame_summary_rows(&summaries, Some(2));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].frame, 1);
        // Tallest frame fills the bar; others scale against it.
        assert!((rows[1].height_frac - 1.0).abs() < 1e-6);
        assert!((rows[0].height_frac - 0.4).abs() < 1e-6);
        assert!(!rows[0].over_budget);
        assert!(rows[1].over_budget);
        assert!(rows[1].selected);
        assert!(!rows[0].selected);
    }

    #[test]
    fn phase_rows_cover_seven_phases_with_longest_full_bar() {
        let rows = phase_rows(&detail());
        assert_eq!(rows.len(), 7);
        let render = rows.iter().find(|r| r.name.as_str() == "Render").unwrap();
        assert!((render.frac - 1.0).abs() < 1e-6);
        assert_eq!(render.ms_text.as_str(), "10.000 ms");
        let update = rows.iter().find(|r| r.name.as_str() == "Update").unwrap();
        assert!((update.frac - 0.4).abs() < 1e-6);
    }

    #[test]
    fn system_rows_sorted_longest_first_and_normalized() {
        let rows = system_rows(&detail());
        assert_eq!(rows[0].name.as_str(), "render_prep");
        assert!((rows[0].frac - 1.0).abs() < 1e-6);
        assert!((rows[1].frac - 0.5).abs() < 1e-6);
        assert_eq!(rows[0].ms_text.as_str(), "3.000 ms");
    }

    #[test]
    fn span_rows_preserve_depth_and_order() {
        let rows = span_rows(&detail());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[1].name.as_str(), "pathfind");
        assert_eq!(rows[1].depth, 1);
    }

    #[test]
    fn gpu_pass_rows_empty_when_none_captured() {
        assert!(gpu_pass_rows(&detail()).is_empty());
    }

    #[test]
    fn profiler_status_reports_frame_ms_and_fps() {
        let status = profiler_status(&detail());
        assert!(status.contains("Frame 42"), "got {status:?}");
        assert!(status.contains("16.00 ms"), "got {status:?}");
        assert!(status.contains("fps"), "got {status:?}");
    }

    fn inspector_row_named(name: &str) -> InspectorRow {
        InspectorRow {
            name: SharedString::from(name),
            array_index: -1,
            ..Default::default()
        }
    }

    #[test]
    fn replace_model_rows_same_length_keeps_handle_and_updates_data() {
        // The persistent inspector model the bridge holds: a same-length refresh
        // (the common case after a field commit) must update rows in place
        // without swapping the model, so ListView delegates and the focused
        // field survive.
        let model = Rc::new(VecModel::from(vec![
            inspector_row_named("alpha"),
            inspector_row_named("beta"),
        ]));
        let before = Rc::as_ptr(&model);

        replace_model_rows(
            &model,
            vec![
                inspector_row_named("alpha-2"),
                inspector_row_named("beta-2"),
            ],
        );

        assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
        assert_eq!(model.row_count(), 2);
        assert_eq!(model.row_data(0).unwrap().name.as_str(), "alpha-2");
        assert_eq!(model.row_data(1).unwrap().name.as_str(), "beta-2");
    }

    #[test]
    fn replace_model_rows_different_length_replaces_contents() {
        // A length change (selection change, fold toggle, add/remove component)
        // rebuilds the contents wholesale; dropping focus there is expected.
        let model = Rc::new(VecModel::from(vec![inspector_row_named("only")]));
        let before = Rc::as_ptr(&model);

        replace_model_rows(
            &model,
            vec![
                inspector_row_named("first"),
                inspector_row_named("second"),
                inspector_row_named("third"),
            ],
        );

        assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
        assert_eq!(model.row_count(), 3);
        assert_eq!(model.row_data(0).unwrap().name.as_str(), "first");
        assert_eq!(model.row_data(2).unwrap().name.as_str(), "third");
    }

    #[test]
    fn task_status_label_maps_every_job_status() {
        assert_eq!(task_status_label(&EditorJobStatus::Queued), "queued");
        assert_eq!(task_status_label(&EditorJobStatus::Running), "running");
        assert_eq!(task_status_label(&EditorJobStatus::Succeeded), "done");
        assert_eq!(task_status_label(&EditorJobStatus::Failed), "failed");
        assert_eq!(task_status_label(&EditorJobStatus::Cancelled), "cancelled");
    }

    #[test]
    fn task_rows_map_snapshot_jobs_with_status_and_progress() {
        use acacia_editor::service::{EditorCommandErrorKind, EditorJobKind, EditorService};

        let mut service = EditorService::new();
        let running = service.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        service.start_job(running);
        service.update_job_progress(running, 40, "Compiling.");
        let failed = service.enqueue_job(EditorJobKind::ImportAssets, "Import");
        service.start_job(failed);
        service.fail_job(
            failed,
            EditorCommandErrorKind::ExternalTool,
            "Import failed.",
        );

        let snapshot = service.snapshot();
        let rows = task_rows(&snapshot);
        assert_eq!(rows.len(), 2);

        let build = &rows[0];
        assert_eq!(build.id, running.as_u64() as i32);
        assert_eq!(build.label.as_str(), "Build Scripts");
        assert_eq!(build.status.as_str(), "running");
        assert_eq!(build.progress, 40);
        assert_eq!(build.message.as_str(), "Compiling.");
        assert!(build.is_running);
        assert!(!build.is_failed);

        let import = &rows[1];
        assert_eq!(import.status.as_str(), "failed");
        assert!(!import.is_running);
        assert!(import.is_failed);
        assert_eq!(import.message.as_str(), "Import failed.");
    }

    #[test]
    fn task_rows_empty_for_snapshot_without_jobs() {
        let state = acacia_editor::state::EditorState::default();
        let snapshot = state.snapshot();
        assert!(task_rows(&snapshot).is_empty());
    }
}
