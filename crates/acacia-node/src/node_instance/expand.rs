use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::normalize::*;
use super::types::*;

#[derive(Clone, Default)]
struct RootTransforms {
    #[cfg(feature = "dimension-3d")]
    transform_3d: TransformData3D,
    #[cfg(feature = "dimension-2d")]
    transform_2d: Option<TransformData2D>,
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
    resolver: &mut dyn NodeInstanceResolver,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    crate::load::validate_node_file(&node_file)?;
    let mut out_nodes: Vec<NodeData> = Vec::with_capacity(node_file.nodes.len());
    let mut metas: Vec<InstanceRootMeta> = Vec::new();

    for node in &node_file.nodes {
        let Some(path) = node.instance.clone() else {
            out_nodes.push(node.clone());
            continue;
        };
        let source = resolver.resolve(&path)?;
        crate::load::validate_node_file(&source)?;
        let mut guard = HashSet::new();
        let sub = expand_instance_inner(node, &source, resolver, &mut guard)?;
        metas.push(InstanceRootMeta {
            instance_root_id: node.id,
            source_path: path.to_string(),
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
/// resolved `source`. `cycle_guard` holds the chain of source paths currently
/// being expanded; the caller may pass an empty set.
pub fn expand_instance(
    instance_node: &NodeData,
    source: &NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
) -> Result<ExpandedSubtree, NodeError> {
    crate::load::validate_node_file(source)?;
    expand_instance_inner(instance_node, source, resolver, cycle_guard)
}

fn expand_instance_inner(
    instance_node: &NodeData,
    source: &NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
) -> Result<ExpandedSubtree, NodeError> {
    let source_path = instance_node.instance.clone().unwrap_or_default();
    let mut subtree = ExpandedSubtree {
        nodes: Vec::new(),
        source_to_expanded: HashMap::new(),
        meta: Vec::new(),
        warnings: Vec::new(),
    };
    let root_transforms = RootTransforms {
        #[cfg(feature = "dimension-3d")]
        transform_3d: instance_node.transform_3d.clone().unwrap_or_default(),
        #[cfg(feature = "dimension-2d")]
        transform_2d: instance_node.transform_2d.clone(),
    };
    expand_internal(
        instance_node.id,
        &instance_node.name,
        instance_node.order,
        instance_node.parent,
        &root_transforms,
        instance_node.overrides.as_ref(),
        &source_path,
        source,
        resolver,
        cycle_guard,
        &mut subtree,
    )?;
    Ok(subtree)
}

#[allow(clippy::too_many_arguments)]
fn expand_internal(
    root_id: Uuid,
    root_name: &str,
    root_order: i32,
    root_parent: Option<Uuid>,
    _root_transforms: &RootTransforms,
    overrides: Option<&acacia_binary::Table>,
    source_path: &str,
    source: &NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    if !cycle_guard.insert(source_path.to_string()) {
        return Err(NodeError::CyclicInstance(source_path.to_string()));
    }
    let result = expand_body(
        root_id,
        root_name,
        root_order,
        root_parent,
        _root_transforms,
        overrides,
        source_path,
        source,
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
    root_name: &str,
    root_order: i32,
    root_parent: Option<Uuid>,
    _root_transforms: &RootTransforms,
    overrides: Option<&acacia_binary::Table>,
    source_path: &str,
    source: &NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    let delta = OverrideDelta::new(overrides)?;

    // A node's kind is defined solely by its source file: reject any attempt to
    // override `dimension` through the delta before doing any work.
    delta.reject_dimension_overrides(root_id)?;

    // Resolve every source node's authoritative dimension so transform overrides
    // can be validated against the target node's kind (a transform override on a
    // general node, or a cross-dimension override, is a load error). This
    // also surfaces a malformed source (missing/disagreeing dimension key) at
    // expansion time. The returned map is keyed by the source-internal node id.
    let source_dims = crate::load::resolve_typed_node_dimensions(source)?;

    // A transform override must match the target node's kind: `transform_3d` only
    // on a 3D node, `transform_2d` only on a 2D node, and neither on a general
    // node. Cross-dimension or general-targeted transform overrides are load
    // errors so a misdirected placement is never silently dropped. Descendant
    // override keys reference the
    // source-internal node id; an orphan key (no matching source node) is left to
    // the existing orphan-warning path.
    for node in &source.nodes {
        let Some(&_dim) = source_dims.get(&node.id) else {
            continue;
        };
        #[cfg(feature = "dimension-3d")]
        if delta.transform_3d_for(false, node.id).is_some() && _dim != NodeDimension::D3 {
            return Err(NodeError::InvalidTransformOverride {
                node: node.id,
                node_kind: _dim.as_serialized_key().to_string(),
                detail: "transform_3d".to_string(),
            });
        }
        #[cfg(feature = "dimension-2d")]
        if delta.transform_2d_for(false, node.id).is_some() && _dim != NodeDimension::D2 {
            return Err(NodeError::InvalidTransformOverride {
                node: node.id,
                node_kind: _dim.as_serialized_key().to_string(),
                detail: "transform_2d".to_string(),
            });
        }
    }

    // Identify the single source root.
    let roots: Vec<&NodeData> = source.nodes.iter().filter(|n| n.parent.is_none()).collect();
    if roots.len() != 1 {
        return Err(NodeError::InvalidRootCount(roots.len()));
    }
    let source_root_id = roots[0].id;

    // Removed-node closure (a removed node drops its descendants too).
    let removed = removed_node_closure(source, &delta.removed_nodes());

    // Precompute id mapping for every (non-removed) source node.
    let mut id_map: HashMap<Uuid, Uuid> = HashMap::new();
    for node in &source.nodes {
        if removed.contains(&node.id) {
            continue;
        }
        let expanded = if node.id == source_root_id {
            root_id
        } else {
            remap_descendant_id(root_id, node.id)
        };
        id_map.insert(node.id, expanded);
    }

    // Warn about overrides that target a node not present in the source.
    warn_orphan_node_overrides(&delta, source, source_path, out);

    for node in topological_sort(&source.nodes) {
        if removed.contains(&node.id) {
            continue;
        }
        let is_root = node.id == source_root_id;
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
            // Nested source: recurse, then overlay the OUTER delta onto its root.
            let nested_path = node.instance.clone().unwrap_or_default();
            let nested_source = resolver.resolve(&nested_path)?;
            crate::load::validate_node_file(&nested_source)?;
            let placement = RootTransforms {
                #[cfg(feature = "dimension-3d")]
                transform_3d: if is_root {
                    _root_transforms.transform_3d.clone()
                } else {
                    let mut transform = node.transform_3d.clone().unwrap_or_default();
                    if let Some(delta) = delta.transform_3d_for(false, node.id) {
                        apply_transform_3d_delta(&mut transform, delta);
                    }
                    transform
                },
                #[cfg(feature = "dimension-2d")]
                transform_2d: if is_root {
                    _root_transforms.transform_2d.clone()
                } else {
                    node.transform_2d.clone()
                },
            };
            let before_len = out.nodes.len();
            let before_meta_len = out.meta.len();
            expand_internal(
                expanded_id,
                &node.name,
                node.order,
                expanded_parent,
                &placement,
                node.overrides.as_ref(),
                &nested_path,
                &nested_source,
                resolver,
                cycle_guard,
                out,
            )?;
            if let Some(nested_root) = out.meta.get_mut(before_meta_len) {
                nested_root.reference_aliases.push((root_id, node.id));
            }
            // Overlay outer component/script deltas that target this nested root.
            if let Some(root_node) = out.nodes.get_mut(before_len) {
                if let Some(c) = delta.section_for(is_root, node.id, "components") {
                    deep_merge(&mut root_node.components, c);
                }
                if let Some(s) = delta.section_for(is_root, node.id, "scripts") {
                    merge_scripts_section(&mut root_node.scripts, s);
                }
                if let Some(refs) = delta.value_for(is_root, node.id, "refs") {
                    root_node.refs = acacia_binary::from_value(refs.clone()).map_err(|error| {
                        NodeError::BinaryDe(format!("instance reference override: {error}"))
                    })?;
                }
                for removed_comp in delta.removed_components(&node_key) {
                    root_node.components.remove(&removed_comp);
                }
                for removed_script in delta.removed_scripts(&node_key) {
                    root_node.scripts.remove(&removed_script);
                }
            }
            out.source_to_expanded.insert(node.id, expanded_id);
            continue;
        }

        // Ordinary node: clone + merge deltas.
        let mut expanded = node.clone();
        expanded.id = expanded_id;
        expanded.parent = expanded_parent;
        expanded.instance = None;
        expanded.overrides = None;

        if is_root {
            expanded.name = Arc::from(root_name);
            expanded.order = root_order;
            // Keep the root's transform key matching its own dimension: a 3D root
            // takes the 3D placement, a 2D root takes the 2D placement, a general
            // root carries neither. (`root_transform_3d` is identity when the root
            // authored no 3D table, so we must not force a 3D table onto a
            // non-3D root.)
            #[cfg(feature = "dimension-3d")]
            {
                expanded.transform_3d = node
                    .transform_3d
                    .as_ref()
                    .map(|_| _root_transforms.transform_3d.clone());
            }
            #[cfg(feature = "dimension-2d")]
            {
                expanded.transform_2d = _root_transforms.transform_2d.clone();
            }
        } else {
            #[cfg(feature = "dimension-3d")]
            if let Some(d) = delta.transform_3d_for(false, node.id) {
                let mut t = expanded.transform_3d.clone().unwrap_or_default();
                apply_transform_3d_delta(&mut t, d);
                expanded.transform_3d = Some(t);
            }
            #[cfg(feature = "dimension-2d")]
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
            merge_scripts_section(&mut expanded.scripts, s);
        }
        if let Some(refs) = delta.value_for(is_root, node.id, "refs") {
            expanded.refs = acacia_binary::from_value(refs.clone()).map_err(|error| {
                NodeError::BinaryDe(format!("instance reference override: {error}"))
            })?;
        }
        for removed_comp in delta.removed_components(&node_key) {
            expanded.components.remove(&removed_comp);
        }
        for removed_script in delta.removed_scripts(&node_key) {
            expanded.scripts.remove(&removed_script);
        }

        out.source_to_expanded.insert(node.id, expanded_id);
        out.meta.push(ExpandedNodeMeta {
            expanded_id,
            source_node_id: node.id,
            source_path: source_path.to_string(),
            source_scope_id: root_id,
            reference_aliases: Vec::new(),
        });
        out.nodes.push(expanded);
    }

    // Structural added child nodes (authored directly on the instance). An
    // added node embeds a full node table, so it is validated like any node: its
    // own declared dimension and the strict direct-edge rule against its
    // attachment point. The default
    // attachment is the instance root, whose kind is the source root's resolved
    // dimension; a dimensional added node under a general root, or a different
    // dimension than a dimensional root, is rejected. An added node that names
    // its own parent attaches there; that edge is covered by the whole-file
    // `validate_dimensional_hierarchy` pass after expansion.
    let root_dim = source_dims.get(&source_root_id).copied();
    for value in delta.added_nodes() {
        match acacia_binary::from_value::<NodeData>(value.clone()) {
            Ok(mut added) => {
                let added_dim = resolve_added_node_dimension(&added)?;
                let attaches_to_root = added.parent.is_none();
                if attaches_to_root {
                    if let Some(parent_dim) = root_dim {
                        crate::load::validate_dimension_edge(
                            added.id, added_dim, root_id, parent_dim,
                        )?;
                    }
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

/// Set of source node ids removed by the delta, plus all of their descendants.
fn removed_node_closure(source: &NodeFile, seeds: &[Uuid]) -> HashSet<Uuid> {
    let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for node in &source.nodes {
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
    source: &NodeFile,
    source_path: &str,
    out: &mut ExpandedSubtree,
) {
    let Some(nodes) = delta
        .table
        .and_then(|t| t.get("nodes"))
        .and_then(acacia_binary::Value::as_table)
    else {
        return;
    };
    let known: HashSet<Uuid> = source.nodes.iter().map(|n| n.id).collect();
    for key in nodes.keys() {
        match key.parse::<Uuid>() {
            Ok(id) if known.contains(&id) => {}
            _ => out.warnings.push(format!(
                "instance '{source_path}' overrides node '{key}' which is not in the source"
            )),
        }
    }
}

/// Recursive table overlay: scalar/array overlay replaces; tables merge.
fn deep_merge(base: &mut acacia_binary::Table, overlay: &acacia_binary::Table) {
    for (key, value) in overlay {
        match (base.get_mut(key), value) {
            (
                Some(acacia_binary::Value::Table(base_child)),
                acacia_binary::Value::Table(overlay_child),
            ) => {
                deep_merge(base_child, overlay_child);
            }
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Overlay an instance override's `scripts` section onto a prototype node's
/// `scripts` table, routing each entry by its authored name's language.
///
/// - **Managed (C#)** entries keep the existing recursive [`deep_merge`]
///   behavior byte-for-byte: field-map canonicalization already flattened their
///   field keys, so the schema-driven overlay stays authoritative.
/// - **Native (Rust)** entries take a schema-less, top-level key-wise overlay:
///   the instance's value for each top-level field key replaces the prototype's,
///   and field keys present only in the prototype survive. Native fields are
///   typed at attach time from the plugin's own blob, so no C# field map is
///   needed here. The strict format matches every native script name exactly.
///
/// For a scripts section that contains only managed entries this is identical to
/// `deep_merge`.
fn merge_scripts_section(base: &mut acacia_binary::Table, overlay: &acacia_binary::Table) {
    for (name, overlay_value) in overlay {
        match (
            is_native_script_name(name),
            base.get_mut(name),
            overlay_value,
        ) {
            // Native script present on both sides: shallow, top-level key-wise merge.
            (
                true,
                Some(acacia_binary::Value::Table(base_fields)),
                acacia_binary::Value::Table(overlay_fields),
            ) => {
                for (key, value) in overlay_fields {
                    base_fields.insert(key.clone(), value.clone());
                }
            }
            // Managed script present on both sides: recursive overlay (unchanged).
            (
                false,
                Some(acacia_binary::Value::Table(base_child)),
                acacia_binary::Value::Table(overlay_child),
            ) => {
                deep_merge(base_child, overlay_child);
            }
            // New entry, or a non-table on either side: replace wholesale.
            _ => {
                base.insert(name.clone(), overlay_value.clone());
            }
        }
    }
}

#[cfg(feature = "dimension-3d")]
fn apply_transform_3d_delta(base: &mut TransformData3D, delta: &acacia_binary::Table) {
    if delta.contains_key(crate::COMPONENT_METADATA_TABLE) {
        base.metadata.enabled = crate::component_table_enabled(delta);
    }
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

#[cfg(feature = "dimension-2d")]
fn apply_transform_2d_delta(base: &mut TransformData2D, delta: &acacia_binary::Table) {
    if delta.contains_key(crate::COMPONENT_METADATA_TABLE) {
        base.metadata.enabled = crate::component_table_enabled(delta);
    }
    if let Some(p) = delta.get("position").and_then(toml_f32_array::<2>) {
        base.position = p;
    }
    if let Some(r) = delta
        .get("rotation")
        .and_then(acacia_binary::Value::as_float)
    {
        base.rotation = r as f32;
    }
    if let Some(s) = delta.get("scale").and_then(toml_f32_array::<2>) {
        base.scale = s;
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn toml_f32_array<const N: usize>(value: &acacia_binary::Value) -> Option<[f32; N]> {
    let arr = value.as_array()?;
    if arr.len() != N {
        return None;
    }
    let mut out = [0.0f32; N];
    for (slot, item) in out.iter_mut().zip(arr) {
        *slot = match item {
            acacia_binary::Value::Float(f) => *f as f32,
            acacia_binary::Value::Integer(i) => *i as f32,
            _ => return None,
        };
    }
    Some(out)
}
