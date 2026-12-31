/// The `kind` of an Add Component row that heads a group rather than offering
/// something to attach. Its `name` and `value` are the group's label.
pub const COMPONENT_GROUP_KIND: &str = "Group";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComponentOptionRow {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub value: String,
    pub icon: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReferenceOptionRow {
    pub label: String,
    pub value: String,
    pub path: String,
    pub kind: String,
    pub depth: i32,
    pub is_folder: bool,
    pub expanded: bool,
    pub has_children: bool,
}

use std::collections::HashSet;

use crate::asset_tree;
use crate::state::{AssetEntry, EditorPanelSnapshot, Node, component_attaches_to};
use acacia_api_desc::{ComponentCategory, ComponentDescriptor, EditorIcons};

use super::assets::{asset_folder_tree_rows, reference_asset_matches, search_asset_leaf_row};
use super::hierarchy::{child_indices_sorted, root_indices_sorted};

/// One thing the Add Component picker may offer: a native component or a
/// compiled script, each described by its component descriptor.
struct ComponentCandidate<'a> {
    descriptor: &'a ComponentDescriptor,
    kind: &'static str,
    fallback_icon: &'static str,
    /// What attaching it sends: a component's name, a script's full name.
    value: &'a str,
    attached: bool,
}

/// The Add Component picker's rows for the inspected node.
///
/// With no filter the rows are grouped: each group is a
/// [`COMPONENT_GROUP_KIND`] header naming a category (a script's
/// `AddComponentMenu` path up to its last segment is its category), then its
/// members by menu order, then by name, with no caption under each. Groups sort
/// by label. A filter flattens the list to the matches by name, each captioned
/// with its group.
pub fn component_options(snapshot: &EditorPanelSnapshot, filter: &str) -> Vec<ComponentOptionRow> {
    if snapshot.inspector_target_type != "node" {
        return Vec::new();
    }
    let target_nodes: Vec<&Node> = if snapshot.inspector_selection_count > 1 && !snapshot.inspector_locked {
        let mut seen = HashSet::new();
        std::iter::once(&snapshot.inspector_target_id)
            .chain(snapshot.selected_node_ids.iter())
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|id| snapshot.nodes.iter().find(|node| &node.id == id))
            .map(|node| &**node)
            .collect()
    } else {
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.inspector_target_id)
            .map(|node| &**node)
            .into_iter()
            .collect()
    };
    if target_nodes.is_empty() {
        return Vec::new();
    }

    // Native components and scripts are both offered from their descriptors,
    // under one rule. Only what may legally attach to every inspected node's
    // dimension is offered: a general node accepts only `Any` descriptors; a
    // dimensional node accepts `Any` plus its own dimension. A component or
    // script already attached to every selected node is omitted.
    let filter = filter.trim().to_lowercase();
    let components = snapshot
        .component_descriptors
        .iter()
        .map(|descriptor| ComponentCandidate {
            descriptor,
            kind: "Component",
            fallback_icon: EditorIcons::DOCUMENT,
            value: descriptor.name.as_str(),
            attached: target_nodes
                .iter()
                .all(|node| node.components.contains_key(&descriptor.name)),
        });
    let scripts = snapshot.script_behaviors.iter().map(|behavior| ComponentCandidate {
        descriptor: &behavior.descriptor,
        kind: "Script",
        fallback_icon: EditorIcons::SCRIPT,
        value: behavior.full_name.as_str(),
        attached: target_nodes.iter().all(|node| {
            node.scripts
                .keys()
                .any(|name| name == &behavior.simple_name || behavior.is_named(name))
        }),
    });
    let mut rows = components
        .chain(scripts)
        .filter(|candidate| {
            let descriptor = candidate.descriptor;
            !candidate.attached
                && descriptor.classification.authoring
                && !descriptor.classification.hidden
                && target_nodes
                    .iter()
                    .all(|node| component_attaches_to(descriptor.dimension, node.dimension()))
                && component_descriptor_matches(descriptor, &filter)
        })
        .map(|candidate| {
            let row = ComponentOptionRow {
                name: String::from(component_display_name(candidate.descriptor)),
                // Just the category: the name is already shown bold above this
                // caption, so re-printing it here (plus the raw internal
                // DescriptorKey, e.g. "acacia.render3d.PointLight3D") was pure
                // redundant noise (dogfood finding E13).
                path: component_category_label(&candidate.descriptor.category),
                kind: String::from(candidate.kind),
                value: String::from(candidate.value),
                icon: String::from(candidate.descriptor.icon.as_deref().unwrap_or(candidate.fallback_icon)),
            };
            (candidate.descriptor.menu_order, row)
        })
        .collect::<Vec<_>>();
    let grouped = filter.is_empty();
    rows.sort_by(|(left_order, left), (right_order, right)| {
        let placement = if grouped {
            left.path
                .cmp(&right.path)
                .then(left_order.cmp(right_order))
                .then_with(|| left.name.cmp(&right.name))
        } else {
            left.name.cmp(&right.name).then_with(|| left.path.cmp(&right.path))
        };
        placement
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.value.cmp(&right.value))
    });
    let mut seen = HashSet::new();
    rows.retain(|(_, row)| seen.insert((row.kind.clone(), row.value.clone())));
    if !grouped {
        return rows.into_iter().map(|(_, row)| row).collect();
    }
    let mut options = Vec::with_capacity(rows.len());
    let mut current = None;
    for (_, mut row) in rows {
        let group = std::mem::take(&mut row.path);
        if current.as_ref() != Some(&group) {
            options.push(ComponentOptionRow {
                name: group.clone(),
                path: String::new(),
                kind: String::from(COMPONENT_GROUP_KIND),
                value: group.clone(),
                icon: String::new(),
            });
            current = Some(group);
        }
        options.push(row);
    }
    options
}

/// Build the hierarchical option model for an asset/node reference picker.
///
/// `kind` selects the source list ("asset" -> assets, "node" -> nodes);
/// any other value yields just the "None" row. The list always leads with a
/// "None" leaf whose empty value clears the reference (the backend accepts
/// `""`).
///
/// For "asset", `asset_kind` is the expected asset descriptor key (e.g.
/// "Texture") and the candidate set is pre-filtered to assets of that kind
/// exactly. An empty `filter` renders a collapsible folder tree (folders with no
/// matching asset transitively are omitted; folders in `collapsed` hide their
/// contents); a non-empty `filter` flattens to the matching asset leaves, each
/// labeled with its containing folder.
///
/// `collapsed` is the set of folder paths the user has collapsed; empty means
/// every folder is expanded (the state on open).
///
/// For "node", the candidate set is the world node tree, rendered as a
/// depth-annotated tree (no folder/expansion machinery — nodes have no folders);
/// a non-empty `filter` flattens to matching node leaves.
pub fn reference_options(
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
                        .filter(|asset| reference_asset_matches(asset, &filter))
                        .map(|asset| search_asset_leaf_row(asset)),
                );
            }
        }
        "node" => rows.extend(node_tree_rows(snapshot, asset_kind, &filter)),
        _ => {}
    }
    rows
}

/// The leading "None" clear leaf shared by every picker kind.
fn reference_none_row() -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: String::from("None"),
        value: String::new(),
        path: String::new(),
        kind: String::new(),
        depth: 0,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

/// Restrict `assets` to those whose kind matches the expected `asset_kind`.
/// An empty `asset_kind` (a bare AssetRef or script reference) keeps every
/// visible asset.
///
/// `AssetRef<AcaciaDataAsset>` (expected key normalizing to "acaciadataasset", or the
/// catalog id `acacia.asset.data`) is the base data-asset reference: it accepts
/// ANY data asset. Concrete game data
/// types register under their own type name (e.g. "WeaponStatsData"), so an
/// entry carrying a harvested `data_type_name` also matches that exact type.
/// `AssetRef<MaterialAsset>` (expected key "material") is the base material
/// reference: it accepts authored material asset variants only.
pub fn filter_assets_by_kind<'a>(assets: &'a [AssetEntry], asset_kind: &str) -> Vec<&'a AssetEntry> {
    assets
        .iter()
        .filter(|asset| asset_tree::is_user_visible_path(&asset.path))
        .filter(|asset| asset_matches_kind(asset, asset_kind))
        .collect()
}

/// Whether a reference expecting `asset_kind` can hold `asset`, by the rule
/// [`filter_assets_by_kind`] describes.
pub fn asset_matches_kind(asset: &AssetEntry, asset_kind: &str) -> bool {
    if asset_kind.trim().is_empty() {
        return true;
    }
    let expected = normalize_asset_kind(asset_kind);
    let wants_any_data = matches!(expected.as_str(), "acaciadataasset" | "acaciaassetdata");
    let wants_any_material = expected == "material";
    let actual = normalize_asset_kind(&asset.kind);
    actual == expected
        || (wants_any_data && (actual == "acaciaassetdata" || asset.data_type_name.is_some()))
        || (wants_any_material && is_material_asset_kind_key(&actual))
        || asset
            .data_type_name
            .as_deref()
            .map(|name| normalize_asset_kind(name) == expected)
            .unwrap_or(false)
}

fn is_material_asset_kind_key(kind: &str) -> bool {
    matches!(
        kind,
        "material" | "acaciamaterialunlitmaterial" | "acaciamaterialpbrmaterial" | "acaciamaterialstylizedmaterial"
    )
}

fn normalize_asset_kind(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Build the depth-annotated node-tree rows for the node picker. With an empty
/// `filter` this is a pre-order tree (mirroring the World Hierarchy panel's
/// indentation); a non-empty `filter` flattens to matching node leaves at depth
/// 0. Nodes have no collapse state in the picker, so the whole tree is shown.
fn node_tree_rows(snapshot: &EditorPanelSnapshot, component_type: &str, filter: &str) -> Vec<ReferenceOptionRow> {
    let nodes = &snapshot.nodes;
    let component_filter = node_component_filter(snapshot, component_type);
    if !filter.is_empty() {
        return nodes
            .iter()
            .filter(|node| node_matches_component_type(node, &component_filter))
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
        if node_matches_component_type(&nodes[index], &component_filter) {
            rows.push(node_leaf_row(&nodes[index], depth));
        }
        for child_index in child_indices_sorted(nodes, &nodes[index].id).into_iter().rev() {
            stack.push((child_index, depth + 1));
        }
    }
    rows
}

enum NodeComponentFilter<'a> {
    Any,
    /// The names of the native components that satisfy the field: the one its
    /// key names, or every member of the group it names.
    Native(Vec<&'a str>),
    Script(&'a str),
    Unknown,
}

fn node_component_filter<'a>(snapshot: &'a EditorPanelSnapshot, component_type: &'a str) -> NodeComponentFilter<'a> {
    let component_type = component_type.trim();
    if component_type.is_empty() {
        return NodeComponentFilter::Any;
    }
    if let Some(script_name) = [crate::state::MANAGED_SCRIPT_KEY_PREFIX, "script://Rust/"]
        .into_iter()
        .find_map(|prefix| component_type.strip_prefix(prefix))
    {
        return NodeComponentFilter::Script(script_name);
    }
    let names: Vec<&str> = snapshot
        .component_descriptors
        .iter()
        .filter(|descriptor| {
            descriptor.key.as_str() == component_type
                || descriptor
                    .groups
                    .iter()
                    .any(|group| group.key.as_str() == component_type)
        })
        .map(|descriptor| descriptor.name.as_str())
        .collect();
    if names.is_empty() {
        NodeComponentFilter::Unknown
    } else {
        NodeComponentFilter::Native(names)
    }
}

fn node_matches_component_type(node: &Node, filter: &NodeComponentFilter<'_>) -> bool {
    match filter {
        NodeComponentFilter::Any => true,
        NodeComponentFilter::Native(names) => names.iter().any(|name| node.components.contains_key(*name)),
        NodeComponentFilter::Script(script_name) => node.scripts.contains_key(*script_name),
        NodeComponentFilter::Unknown => false,
    }
}

/// A single selectable node leaf row in the node picker.
fn node_leaf_row(node: &Node, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: entity_label(node),
        value: String::from(node.id.as_str()),
        path: String::new(),
        kind: String::new(),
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

pub fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.trim().is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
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
        ComponentCategory::UI => "UI".to_string(),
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

pub fn component_picker_message(snapshot: &EditorPanelSnapshot) -> String {
    // Native component descriptors (Transform, Camera3D, ...) load unconditionally
    // at project open and are never empty, so gating on them here would hide the
    // real script-discovery error behind the generic fallback forever. Gate on
    // `script_behaviors` instead, which is legitimately empty until a script
    // build succeeds.
    if snapshot.script_behaviors.is_empty()
        && let Some(error) = &snapshot.script_behavior_discovery_error
    {
        return error.clone();
    }
    "No attachable components".to_string()
}

/// Whether the Add Component empty state should offer a "Build Scripts" call
/// to action. True exactly when [`component_picker_message`] is surfacing the
/// real script-discovery error rather than the generic "no components"
/// fallback, since Build Scripts only resolves that one state.
pub fn component_picker_needs_build(snapshot: &EditorPanelSnapshot) -> bool {
    snapshot.script_behaviors.is_empty() && snapshot.script_behavior_discovery_error.is_some()
}

/// Picker label for a world node: its name, falling back to the id when the
/// name is empty (entities have no filesystem path to show).
pub fn entity_label(node: &Node) -> String {
    if node.name.trim().is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    }
}
