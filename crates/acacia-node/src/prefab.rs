//! Prefab instance expansion and per-property override merging.
//!
//! A scene persists a prefab instance as a single node carrying
//! `instance = <prefab path>` plus an `overrides` delta table; the prefab's
//! descendant structure lives in the prefab [`NodeFile`] and is materialized
//! here at load time. The same merge core is used by the runtime loader
//! ([`crate::load`]) and by the editor preview, so the two cannot drift.
//!
//! ## Override-delta schema (lives only on the instance-root node's `overrides`)
//!
//! ```toml
//! [node.overrides]
//! schema = 1                       # optional; absent => 1
//!
//! [node.overrides.components.Health]      # root component field deltas
//! max_hp = 50
//!
//! [node.overrides.scripts.EnemyAI]        # root script field deltas
//! speed = 9.0
//!
//! # nested descendant deltas, keyed by the PREFAB-INTERNAL node UUID:
//! [node.overrides.nodes."1111...-0002".components.Health]
//! max_hp = 25
//! [node.overrides.nodes."1111...-0002".transform_3d]
//! position = [0.0, 2.0, 0.0]
//!
//! [node.overrides.structural]
//! removed_components = { "self" = ["Speed"] }   # node-key -> [friendly component names]
//! removed_nodes = ["1111...-0003"]              # prefab-internal node UUIDs to drop
//! # added_nodes = [ <full NodeData tables> ]    # extra children authored on the instance
//! ```
//!
//! The instance-root's own placement transform is the root's authored
//! `transform_3d`/`transform_2d` (no separate root transform delta is read);
//! descendant transform overrides use `nodes.<uuid>.transform_3d`.

use std::collections::{HashMap, HashSet, VecDeque};

use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{NodeData, NodeFile, Transform2DData, Transform3DData};
use crate::load::topological_sort;

/// Node-key alias for the instance root inside the `structural` maps.
pub const SELF_KEY: &str = "self";

/// Resolves a prefab `source_path` to its [`NodeFile`]. Keeps `acacia-node`
/// free of any filesystem / asset-system dependency: callers supply the lookup.
pub trait PrefabResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError>;
}

/// Per-expanded-node provenance, consumed by the runtime to attach
/// [`crate::NodeInstanceSource`]. `prefab_node_id` is the id within the prefab
/// the node came from; `source_path` is that prefab's path (differs per level
/// for nested instances).
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedNodeMeta {
    pub expanded_id: Uuid,
    pub prefab_node_id: Uuid,
    pub source_path: String,
}

/// Result of expanding one instance node against its prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedSubtree {
    /// Expanded, merged, reparented nodes (root first), with `instance`/`overrides` cleared.
    pub nodes: Vec<NodeData>,
    /// Map from prefab-internal node UUID -> expanded UUID (root maps to the instance id).
    pub prefab_to_expanded: HashMap<Uuid, Uuid>,
    /// Provenance for every expanded node, in `nodes` order.
    pub meta: Vec<ExpandedNodeMeta>,
    /// Non-fatal issues (e.g. an `overrides.nodes.<uuid>` key matching no prefab node).
    pub warnings: Vec<String>,
}

/// Deterministic, collision-free expanded id for a prefab descendant. Pure in
/// `(instance_root, prefab_node)` so override keys (which reference the
/// prefab-internal id) stay resolvable across loads.
pub fn remap_descendant_id(instance_root: Uuid, prefab_node: Uuid) -> Uuid {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(instance_root.as_bytes());
    bytes[16..].copy_from_slice(prefab_node.as_bytes());
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &bytes)
}

/// Typed view over an instance node's `overrides` delta table.
pub struct OverrideDelta<'a> {
    table: Option<&'a toml::Table>,
}

impl<'a> OverrideDelta<'a> {
    pub fn new(table: Option<&'a toml::Table>) -> Self {
        Self { table }
    }

    fn root_section(&self, section: &str) -> Option<&'a toml::Table> {
        self.table?.get(section)?.as_table()
    }

    fn node_table(&self, node_id: Uuid) -> Option<&'a toml::Table> {
        self.table?
            .get("nodes")?
            .as_table()?
            .get(&node_id.to_string())?
            .as_table()
    }

    fn node_section(&self, node_id: Uuid, section: &str) -> Option<&'a toml::Table> {
        self.node_table(node_id)?.get(section)?.as_table()
    }

    /// Component/script field deltas for a node (`is_root` selects the
    /// top-level section vs the `nodes.<uuid>` section).
    pub fn section_for(
        &self,
        is_root: bool,
        node_id: Uuid,
        section: &str,
    ) -> Option<&'a toml::Table> {
        if is_root {
            self.root_section(section)
        } else {
            self.node_section(node_id, section)
        }
    }

    /// Descendant transform_3d override (root placement is the node's own transform).
    pub fn transform_3d_for(&self, is_root: bool, node_id: Uuid) -> Option<&'a toml::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_3d")
        }
    }

    pub fn transform_2d_for(&self, is_root: bool, node_id: Uuid) -> Option<&'a toml::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_2d")
        }
    }

    fn structural(&self) -> Option<&'a toml::Table> {
        self.root_section("structural")
    }

    /// Friendly component names removed from the given node key
    /// (`SELF_KEY` for the root, else the prefab-internal UUID string).
    pub fn removed_components(&self, node_key: &str) -> Vec<String> {
        self.structural()
            .and_then(|s| s.get("removed_components"))
            .and_then(toml::Value::as_table)
            .and_then(|m| m.get(node_key))
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Prefab-internal node UUIDs to drop from the expansion (descendants drop with them).
    pub fn removed_nodes(&self) -> Vec<Uuid> {
        self.structural()
            .and_then(|s| s.get("removed_nodes"))
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|s| s.parse::<Uuid>().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Extra child nodes authored directly on the instance (full `NodeData` tables).
    pub fn added_nodes(&self) -> Vec<&'a toml::Value> {
        self.structural()
            .and_then(|s| s.get("added_nodes"))
            .and_then(toml::Value::as_array)
            .map(|arr| arr.iter().collect())
            .unwrap_or_default()
    }
}

/// Provenance for one top-level instance after expansion: which expanded
/// entity is the instance root and the per-member source mapping used to
/// attach [`crate::NodeInstanceSource`] at load time.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceRootMeta {
    pub instance_root_id: Uuid,
    pub source_path: String,
    pub members: Vec<ExpandedNodeMeta>,
    pub warnings: Vec<String>,
}

/// Replace every instance node in `node_file` with its expanded subtree,
/// returning the flattened file and per-instance provenance. Plain (non-instance)
/// nodes pass through unchanged.
pub fn expand_all_instances(
    node_file: NodeFile,
    resolver: &mut dyn PrefabResolver,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    let mut out_nodes: Vec<NodeData> = Vec::with_capacity(node_file.nodes.len());
    let mut metas: Vec<InstanceRootMeta> = Vec::new();

    for node in &node_file.nodes {
        let Some(path) = node.instance.clone() else {
            out_nodes.push(node.clone());
            continue;
        };
        let prefab = resolver.resolve(&path)?;
        let mut guard = HashSet::new();
        let sub = expand_instance(node, &prefab, resolver, &mut guard)?;
        metas.push(InstanceRootMeta {
            instance_root_id: node.id,
            source_path: path,
            members: sub.meta,
            warnings: sub.warnings,
        });
        out_nodes.extend(sub.nodes);
    }

    Ok((
        NodeFile {
            header: node_file.header,
            nodes: out_nodes,
        },
        metas,
    ))
}

/// Expand `instance_node` (which must carry `instance = Some(path)`) against its
/// resolved `prefab`. `cycle_guard` holds the chain of prefab paths currently
/// being expanded; the caller may pass an empty set.
pub fn expand_instance(
    instance_node: &NodeData,
    prefab: &NodeFile,
    resolver: &mut dyn PrefabResolver,
    cycle_guard: &mut HashSet<String>,
) -> Result<ExpandedSubtree, NodeError> {
    let source_path = instance_node.instance.clone().unwrap_or_default();
    let mut subtree = ExpandedSubtree {
        nodes: Vec::new(),
        prefab_to_expanded: HashMap::new(),
        meta: Vec::new(),
        warnings: Vec::new(),
    };
    // The instance root's 3D placement defaults to identity when the instance
    // node authored no `[node.transform_3d]` table (general/2D instance nodes, or
    // a 3D node left at identity). Deep override validation is a later task; this
    // preserves the prior identity-on-absent behavior.
    let root_transform_3d = instance_node.transform_3d.clone().unwrap_or_default();
    expand_internal(
        instance_node.id,
        instance_node.parent,
        &root_transform_3d,
        instance_node.transform_2d.as_ref(),
        instance_node.overrides.as_ref(),
        &source_path,
        prefab,
        resolver,
        cycle_guard,
        &mut subtree,
    )?;
    Ok(subtree)
}

#[allow(clippy::too_many_arguments)]
fn expand_internal(
    root_id: Uuid,
    root_parent: Option<Uuid>,
    root_transform_3d: &Transform3DData,
    root_transform_2d: Option<&Transform2DData>,
    overrides: Option<&toml::Table>,
    source_path: &str,
    prefab: &NodeFile,
    resolver: &mut dyn PrefabResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    if !cycle_guard.insert(source_path.to_string()) {
        return Err(NodeError::CyclicInstance(source_path.to_string()));
    }
    let result = expand_body(
        root_id,
        root_parent,
        root_transform_3d,
        root_transform_2d,
        overrides,
        source_path,
        prefab,
        resolver,
        cycle_guard,
        out,
    );
    cycle_guard.remove(source_path);
    result
}

#[allow(clippy::too_many_arguments)]
fn expand_body(
    root_id: Uuid,
    root_parent: Option<Uuid>,
    root_transform_3d: &Transform3DData,
    root_transform_2d: Option<&Transform2DData>,
    overrides: Option<&toml::Table>,
    source_path: &str,
    prefab: &NodeFile,
    resolver: &mut dyn PrefabResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    let delta = OverrideDelta::new(overrides);

    // Identify the single prefab root.
    let roots: Vec<&NodeData> = prefab.nodes.iter().filter(|n| n.parent.is_none()).collect();
    if roots.len() != 1 {
        return Err(NodeError::InvalidRootCount(roots.len()));
    }
    let prefab_root_id = roots[0].id;

    // Removed-node closure (a removed node drops its descendants too).
    let removed = removed_node_closure(prefab, &delta.removed_nodes());

    // Precompute id mapping for every (non-removed) prefab node.
    let mut id_map: HashMap<Uuid, Uuid> = HashMap::new();
    for node in &prefab.nodes {
        if removed.contains(&node.id) {
            continue;
        }
        let expanded = if node.id == prefab_root_id {
            root_id
        } else {
            remap_descendant_id(root_id, node.id)
        };
        id_map.insert(node.id, expanded);
    }

    // Warn about overrides that target a node not present in the prefab.
    warn_orphan_node_overrides(&delta, prefab, source_path, out);

    for node in topological_sort(&prefab.nodes) {
        if removed.contains(&node.id) {
            continue;
        }
        let is_root = node.id == prefab_root_id;
        let expanded_id = id_map[&node.id];
        let expanded_parent = if is_root {
            root_parent
        } else {
            node.parent.and_then(|p| id_map.get(&p).copied())
        };
        let node_key = if is_root {
            SELF_KEY.to_string()
        } else {
            node.id.to_string()
        };

        if node.instance.is_some() {
            // Nested prefab: recurse, then overlay the OUTER delta onto its root.
            let nested_path = node.instance.clone().unwrap_or_default();
            let nested_prefab = resolver.resolve(&nested_path)?;
            let placement_3d = if is_root {
                root_transform_3d.clone()
            } else {
                let mut t = node.transform_3d.clone().unwrap_or_default();
                if let Some(d) = delta.transform_3d_for(false, node.id) {
                    apply_transform_3d_delta(&mut t, d);
                }
                t
            };
            let placement_2d = if is_root {
                root_transform_2d.cloned()
            } else {
                node.transform_2d.clone()
            };
            let before_len = out.nodes.len();
            expand_internal(
                expanded_id,
                expanded_parent,
                &placement_3d,
                placement_2d.as_ref(),
                node.overrides.as_ref(),
                &nested_path,
                &nested_prefab,
                resolver,
                cycle_guard,
                out,
            )?;
            // Overlay outer component/script deltas that target this nested root.
            if let Some(root_node) = out.nodes.get_mut(before_len) {
                if let Some(c) = delta.section_for(is_root, node.id, "components") {
                    deep_merge(&mut root_node.components, c);
                }
                if let Some(s) = delta.section_for(is_root, node.id, "scripts") {
                    deep_merge(&mut root_node.scripts, s);
                }
                for removed_comp in delta.removed_components(&node_key) {
                    root_node.components.remove(&removed_comp);
                }
            }
            out.prefab_to_expanded.insert(node.id, expanded_id);
            continue;
        }

        // Ordinary node: clone + merge deltas.
        let mut expanded = node.clone();
        expanded.id = expanded_id;
        expanded.parent = expanded_parent;
        expanded.instance = None;
        expanded.overrides = None;

        if is_root {
            // Keep the root's transform key matching its own dimension: a 3D root
            // takes the 3D placement, a 2D root takes the 2D placement, a general
            // root carries neither. (`root_transform_3d` is identity when the root
            // authored no 3D table, so we must not force a 3D table onto a
            // non-3D root.)
            expanded.transform_3d = node
                .transform_3d
                .as_ref()
                .map(|_| root_transform_3d.clone());
            expanded.transform_2d = root_transform_2d.cloned();
        } else {
            if let Some(d) = delta.transform_3d_for(false, node.id) {
                let mut t = expanded.transform_3d.clone().unwrap_or_default();
                apply_transform_3d_delta(&mut t, d);
                expanded.transform_3d = Some(t);
            }
            if let (Some(t2), Some(d)) = (
                expanded.transform_2d.as_mut(),
                delta.transform_2d_for(false, node.id),
            ) {
                apply_transform_2d_delta(t2, d);
            }
        }

        if let Some(c) = delta.section_for(is_root, node.id, "components") {
            deep_merge(&mut expanded.components, c);
        }
        if let Some(s) = delta.section_for(is_root, node.id, "scripts") {
            deep_merge(&mut expanded.scripts, s);
        }
        for removed_comp in delta.removed_components(&node_key) {
            expanded.components.remove(&removed_comp);
        }

        out.prefab_to_expanded.insert(node.id, expanded_id);
        out.meta.push(ExpandedNodeMeta {
            expanded_id,
            prefab_node_id: node.id,
            source_path: source_path.to_string(),
        });
        out.nodes.push(expanded);
    }

    // Structural added child nodes (authored directly on the instance).
    for value in delta.added_nodes() {
        match value.clone().try_into::<NodeData>() {
            Ok(mut added) => {
                if added.parent.is_none() {
                    added.parent = Some(root_id);
                }
                added.instance = None;
                added.overrides = None;
                out.nodes.push(added);
            }
            Err(err) => out.warnings.push(format!(
                "instance '{source_path}' has an invalid added_node: {err}"
            )),
        }
    }

    Ok(())
}

/// Set of prefab node ids removed by the delta, plus all of their descendants.
fn removed_node_closure(prefab: &NodeFile, seeds: &[Uuid]) -> HashSet<Uuid> {
    let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for node in &prefab.nodes {
        if let Some(parent) = node.parent {
            children.entry(parent).or_default().push(node.id);
        }
    }
    let mut removed = HashSet::new();
    let mut queue: VecDeque<Uuid> = seeds.iter().copied().collect();
    while let Some(id) = queue.pop_front() {
        if !removed.insert(id) {
            continue;
        }
        if let Some(kids) = children.get(&id) {
            queue.extend(kids.iter().copied());
        }
    }
    removed
}

fn warn_orphan_node_overrides(
    delta: &OverrideDelta,
    prefab: &NodeFile,
    source_path: &str,
    out: &mut ExpandedSubtree,
) {
    let Some(nodes) = delta
        .table
        .and_then(|t| t.get("nodes"))
        .and_then(toml::Value::as_table)
    else {
        return;
    };
    let known: HashSet<Uuid> = prefab.nodes.iter().map(|n| n.id).collect();
    for key in nodes.keys() {
        match key.parse::<Uuid>() {
            Ok(id) if known.contains(&id) => {}
            _ => out.warnings.push(format!(
                "instance '{source_path}' overrides node '{key}' which is not in the prefab"
            )),
        }
    }
}

/// Recursive table overlay: scalar/array overlay replaces; tables merge.
fn deep_merge(base: &mut toml::Table, overlay: &toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(key), value) {
            (Some(toml::Value::Table(base_child)), toml::Value::Table(overlay_child)) => {
                deep_merge(base_child, overlay_child);
            }
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

fn apply_transform_3d_delta(base: &mut Transform3DData, delta: &toml::Table) {
    if let Some(p) = delta.get("position").and_then(toml_f32_array::<3>) {
        base.position = p;
    }
    if let Some(r) = delta.get("rotation").and_then(toml_f32_array::<4>) {
        base.rotation = r;
    }
    if let Some(s) = delta.get("scale").and_then(toml_f32_array::<3>) {
        base.scale = s;
    }
}

fn apply_transform_2d_delta(base: &mut Transform2DData, delta: &toml::Table) {
    if let Some(p) = delta.get("position").and_then(toml_f32_array::<2>) {
        base.position = p;
    }
    if let Some(r) = delta.get("rotation").and_then(toml::Value::as_float) {
        base.rotation = r as f32;
    }
    if let Some(s) = delta.get("scale").and_then(toml_f32_array::<2>) {
        base.scale = s;
    }
}

fn toml_f32_array<const N: usize>(value: &toml::Value) -> Option<[f32; N]> {
    let arr = value.as_array()?;
    if arr.len() != N {
        return None;
    }
    let mut out = [0.0f32; N];
    for (slot, item) in out.iter_mut().zip(arr) {
        *slot = match item {
            toml::Value::Float(f) => *f as f32,
            toml::Value::Integer(i) => *i as f32,
            _ => return None,
        };
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> crate::file::NodeHeader {
        crate::file::NodeHeader {
            id: Uuid::from_u128(0xAB),
            name: "prefab".to_string(),
            format_version: 1,
            settings: Default::default(),
        }
    }

    fn node(id: u128, name: &str, parent: Option<u128>) -> NodeData {
        NodeData {
            id: Uuid::from_u128(id),
            name: name.to_string(),
            order: 0,
            parent: parent.map(Uuid::from_u128),
            dimension: None,
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }
    }

    fn with_component(mut n: NodeData, comp: &str, fields: toml::Table) -> NodeData {
        n.components
            .insert(comp.to_string(), toml::Value::Table(fields));
        n
    }

    fn table(pairs: &[(&str, toml::Value)]) -> toml::Table {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    struct MapResolver(HashMap<String, NodeFile>);
    impl PrefabResolver for MapResolver {
        fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
            self.0
                .get(source_path)
                .cloned()
                .ok_or_else(|| NodeError::UnknownComponent(source_path.to_string()))
        }
    }

    fn no_resolver() -> MapResolver {
        MapResolver(HashMap::new())
    }

    fn instance_of(path: &str, id: u128) -> NodeData {
        let mut n = node(id, "instance", None);
        n.instance = Some(path.to_string());
        n
    }

    #[test]
    fn remap_is_deterministic_and_collision_free() {
        let root = Uuid::from_u128(1);
        let a = Uuid::from_u128(2);
        let b = Uuid::from_u128(3);
        assert_eq!(remap_descendant_id(root, a), remap_descendant_id(root, a));
        assert_ne!(remap_descendant_id(root, a), remap_descendant_id(root, b));
        assert_ne!(remap_descendant_id(root, a), a);
        // different instance roots produce different expanded ids for the same prefab node
        assert_ne!(
            remap_descendant_id(root, a),
            remap_descendant_id(Uuid::from_u128(9), a)
        );
    }

    #[test]
    fn expand_root_component_override() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x10, "Root", None),
                "Health",
                table(&[("max_hp", 100.into())]),
            )],
        };
        let inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "components".into(),
            toml::Value::Table(table(&[(
                "Health",
                toml::Value::Table(table(&[("max_hp", 50.into())])),
            )])),
        );
        let mut inst = inst;
        inst.overrides = Some(overrides);

        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 1);
        let health = result.nodes[0].components["Health"].as_table().unwrap();
        assert_eq!(health["max_hp"].as_integer(), Some(50));
        // root keeps the instance's id and parent
        assert_eq!(result.nodes[0].id, inst.id);
    }

    #[test]
    fn expand_nested_descendant_override() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![
                node(0x10, "Root", None),
                with_component(
                    node(0x11, "Child", Some(0x10)),
                    "Health",
                    table(&[("max_hp", 100.into())]),
                ),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        let child_key = Uuid::from_u128(0x11).to_string();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "components",
                    toml::Value::Table(table(&[(
                        "Health",
                        toml::Value::Table(table(&[("max_hp", 25.into())])),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);

        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 2);
        let child = result
            .nodes
            .iter()
            .find(|n| n.name == "Child")
            .expect("child present");
        assert_eq!(
            child.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
            Some(25)
        );
        // child reparented under the instance root and remapped
        assert_eq!(child.parent, Some(inst.id));
        assert_eq!(
            child.id,
            remap_descendant_id(inst.id, Uuid::from_u128(0x11))
        );
    }

    #[test]
    fn expand_root_transform_uses_instance_placement() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.transform_3d.as_mut().unwrap().position = [5.0, 6.0, 7.0];
        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(
            result.nodes[0].transform_3d.as_ref().unwrap().position,
            [5.0, 6.0, 7.0]
        );
    }

    #[test]
    fn expand_structural_remove_component() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x10, "Root", None),
                "Speed",
                table(&[("value", 3.into())]),
            )],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "removed_components",
                toml::Value::Table(table(&[(
                    SELF_KEY,
                    toml::Value::Array(vec!["Speed".into()]),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert!(!result.nodes[0].components.contains_key("Speed"));
    }

    #[test]
    fn expand_structural_removed_node_drops_descendants() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![
                node(0x10, "Root", None),
                node(0x11, "Branch", Some(0x10)),
                node(0x12, "Leaf", Some(0x11)),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "removed_nodes",
                toml::Value::Array(vec![Uuid::from_u128(0x11).to_string().into()]),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 1);
        assert_eq!(result.nodes[0].name, "Root");
    }

    #[test]
    fn expand_nested_prefab() {
        let inner = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x20, "InnerRoot", None),
                "Health",
                table(&[("max_hp", 7.into())]),
            )],
        };
        let outer = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "OuterRoot", None), {
                let mut nested = node(0x11, "Nested", Some(0x10));
                nested.instance = Some("inner".to_string());
                nested
            }],
        };
        let mut resolver = MapResolver(HashMap::from([("inner".to_string(), inner)]));
        let inst = instance_of("outer", 0xF0);
        let mut all = HashMap::from([("outer".to_string(), outer.clone())]);
        let _ = all.remove("outer");
        let result = expand_instance(&inst, &outer, &mut resolver, &mut HashSet::new()).unwrap();
        // OuterRoot + InnerRoot
        assert_eq!(result.nodes.len(), 2);
        let inner_root = result.nodes.iter().find(|n| n.name == "InnerRoot").unwrap();
        assert_eq!(
            inner_root.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
            Some(7)
        );
        // nested root id = remap(outer_instance, nested_node) and reparented under outer root
        let nested_expanded = remap_descendant_id(inst.id, Uuid::from_u128(0x11));
        assert_eq!(inner_root.id, nested_expanded);
        assert_eq!(inner_root.parent, Some(inst.id));
    }

    #[test]
    fn expand_cycle_detected() {
        // a -> b -> a
        let a = NodeFile {
            header: header(),
            nodes: vec![{
                let mut n = node(0x10, "A", None);
                n.instance = Some("b".to_string());
                n
            }],
        };
        let b = NodeFile {
            header: header(),
            nodes: vec![{
                let mut n = node(0x20, "B", None);
                n.instance = Some("a".to_string());
                n
            }],
        };
        let mut resolver = MapResolver(HashMap::from([
            ("a".to_string(), a.clone()),
            ("b".to_string(), b),
        ]));
        let inst = instance_of("a", 0xF0);
        let err = expand_instance(&inst, &a, &mut resolver, &mut HashSet::new()).unwrap_err();
        assert!(matches!(err, NodeError::CyclicInstance(_)));
    }

    #[test]
    fn expand_warns_on_orphan_node_override() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                Uuid::from_u128(0xDEAD).to_string().as_str(),
                toml::Value::Table(toml::Table::new()),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].contains("not in the prefab"));
    }

    #[test]
    fn expand_added_node_appended_under_root() {
        let prefab = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        let added = node(0x30, "Extra", None);
        let added_value = toml::Value::try_from(&added).unwrap();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "added_nodes",
                toml::Value::Array(vec![added_value]),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &prefab, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let extra = result.nodes.iter().find(|n| n.name == "Extra").unwrap();
        assert_eq!(extra.parent, Some(inst.id));
    }
}
