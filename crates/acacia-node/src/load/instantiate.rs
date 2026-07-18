/// Instantiate a reusable node asset from a TOML string into a World.
///
/// Unlike `load_node`, each entity receives a fresh UUID (via `assign_id`)
/// so the same source node asset can be instantiated multiple times without collisions.
/// An optional `root_transform` overrides the transform of root entities.
pub fn instantiate_node_asset(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
) -> Result<NodeLoadResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_transform, None)
        .map(|result| result.load)
}

pub fn instantiate_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_transform: Option<LocalTransform3D>,
) -> Result<NodeLoadResult, NodeError> {
    // No raw TOML on this path, so explicit-3d presence is unavailable;
    // disagreement detection that depends on an explicit `[node.transform_3d]`
    // table cannot run for a caller that hands us an already-parsed file.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        root_transform,
        None,
    )
    .map(|result| result.load)
}

pub fn instantiate_node_asset_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_transform, source_path)
}

pub fn instantiate_node_file_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    // See `instantiate_node_file`: no raw TOML, so no explicit-3d presence set.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        root_transform,
        source_path,
    )
}

fn instantiate_node_asset_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    instantiate_node_file_internal(
        world,
        registry,
        node_file,
        &explicit_3d,
        root_transform,
        source_path,
    )
}

fn instantiate_node_file_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    #[cfg(feature = "scripting")]
    let mut node_file = {
        let mut node_file = node_file;
        if let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        {
            crate::node_instance::normalize_node_file_script_fields(&mut node_file, field_map)?;
        }
        node_file
    };
    #[cfg(not(feature = "scripting"))]
    let mut node_file = node_file;

    crate::policy::apply_node_load_policy(world, &mut node_file);

    #[cfg(feature = "scripting")]
    let prepared_reference_tables =
        prepare_reference_tables(world, registry, &mut node_file.nodes)?;
    #[cfg(feature = "scripting")]
    let mut reference_tables = prepared_reference_tables.tables;
    #[cfg(feature = "scripting")]
    let reference_warnings = prepared_reference_tables.warnings;
    #[cfg(not(feature = "scripting"))]
    reject_reference_tables_without_scripting(&node_file.nodes)?;
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    // Resolve authoritative per-node dimensions and reject strict-hierarchy edge
    // violations, so reusable node assets respect the same invariant as raw file
    // loads.
    let dims = resolve_node_dimensions(&node_file, explicit_3d)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    let mut root_entities = Vec::new();
    #[cfg(feature = "scripting")]
    let mut warnings = reference_warnings;
    #[cfg(not(feature = "scripting"))]
    let mut warnings: Vec<String> = Vec::new();

    // First pass: spawn entities and assign fresh UUIDs.
    for node in &sorted_nodes {
        let entity = world.spawn();
        world.assign_id(entity);
        uuid_to_entity.insert(node.id, entity);
        all_entities.push(entity);
    }

    // Second pass: set transforms and hierarchy.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        let is_root = node.parent.is_none();

        // Stamp the authoritative dimension marker from the resolved map and
        // attach matching transform component(s). The `root_transform` override
        // is a 3D-root affordance; general nodes carry no transform of any kind.
        let dimension = dims[&node.id];

        // Root placement (root_transform / WorldPose) is only meaningful for a
        // 3D-rooted asset. A general root has no transform to place, and a 2D
        // placement override is not part of this API; both fail loudly rather
        // than dropping the caller's intent.
        if is_root && root_transform.is_some() && dimension != NodeDimension::D3 {
            despawn_entities(world, &all_entities);
            return Err(NodeError::InvalidRootPlacement {
                node: node.id,
                root_kind: dimension.as_serialized_key().to_string(),
            });
        }

        world.register_component::<NodeDimension>("NodeDimension");
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::General => {}
            NodeDimension::D2 => {
                let t2 = node.transform_2d.clone().unwrap_or_default();
                let local_2d = match local_transform_2d_from_data(node.id, &t2) {
                    Ok(local) => local,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.register_component::<LocalTransform2D>("LocalTransform2D");
                world.add_component(entity, local_2d);
            }
            NodeDimension::D3 => {
                let t3 = node.transform_3d.clone().unwrap_or_default();
                let local_transform = if is_root {
                    if let Some(t) = root_transform {
                        match validate_root_transform_override(node.id, t) {
                            Ok(local_transform) => local_transform,
                            Err(err) => {
                                despawn_entities(world, &all_entities);
                                return Err(err);
                            }
                        }
                    } else {
                        match local_transform_from_data(node.id, &t3) {
                            Ok(local_transform) => local_transform,
                            Err(err) => {
                                despawn_entities(world, &all_entities);
                                return Err(err);
                            }
                        }
                    }
                } else {
                    match local_transform_from_data(node.id, &t3) {
                        Ok(local_transform) => local_transform,
                        Err(err) => {
                            despawn_entities(world, &all_entities);
                            return Err(err);
                        }
                    }
                };
                world.register_component::<LocalTransform3D>("LocalTransform3D");
                world.add_component(entity, local_transform);
            }
        }

        Name::register(world);
        if let Err(err) = validate_node_name(node.id, &node.name) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
        if !node.name.is_empty() {
            world.add_component(entity, Name::new(node.name.clone()));
        }

        match node.parent {
            Some(parent_uuid) => {
                let parent_entity = match spawned_entity(&uuid_to_entity, parent_uuid) {
                    Ok(parent_entity) => parent_entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.set_parent(entity, parent_entity);
            }
            None => {
                root_entities.push(entity);
            }
        }
    }

    // A reusable node asset must have exactly one root node.
    if root_entities.len() != 1 {
        despawn_entities(world, &all_entities);
        return Err(NodeError::InvalidRootCount(root_entities.len()));
    }

    if let Some(source_path) = source_path {
        let instance_root = root_entities[0];
        NodeInstanceSource::register(world);
        for node in &sorted_nodes {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            world.add_component(
                entity,
                NodeInstanceSource {
                    source_path: source_path.to_string(),
                    source_node: node.id,
                    instance_root,
                },
            );
        }
    }

    // Third pass: deserialize components.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        if let Err(err) = deserialize_node_components(world, registry, entity, node) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
    }

    // Map each authoring NodeId to the fresh NodeId assigned during this
    // instantiation. Node/component-ref script fields store the *authoring*
    // NodeId of their target; for refs that point inside this same asset we
    // rewrite them to the freshly-spawned NodeId below so the reference resolves
    // within the new instance instead of dangling on the unused authoring UUID.
    #[cfg(feature = "scripting")]
    let authoring_to_new: HashMap<Uuid, Uuid> = uuid_to_entity
        .iter()
        .filter_map(|(authoring_id, entity)| {
            world
                .get_entity_id(*entity)
                .map(|new_id| (*authoring_id, new_id))
        })
        .collect();

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    #[cfg(feature = "scripting")]
    if let Err(err) =
        attach_reference_tables(world, &sorted_nodes, &uuid_to_entity, &mut reference_tables)
    {
        despawn_entities(world, &all_entities);
        return Err(err);
    }

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    #[cfg(feature = "scripting")]
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            let mut pending = PendingScriptFields::default();
            for (script_name, value) in &node.scripts {
                let Some(script_table) = value.as_table() else {
                    let mut value = value.clone();
                    remap_node_ref_fields(world, script_name, &mut value, &authoring_to_new);
                    match toml::to_string(&value) {
                        Ok(s) => {
                            pending.insert_authored(script_name.clone(), s.into_bytes());
                        }
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                        }
                    }
                    continue;
                };
                let enabled = script_table_enabled(script_table);
                let mut value = toml::Value::Table(script_fields_without_metadata(script_table));
                remap_node_ref_fields(world, script_name, &mut value, &authoring_to_new);
                let bytes = if crate::node_instance::is_native_script_name(script_name) {
                    // Native (Rust) fields are staged as compact TLV; `value`
                    // stays a table across the (native-noop) ref remap.
                    value
                        .as_table()
                        .map(acacia_scripting_core::field_tlv::encode_toml_table)
                } else {
                    match toml::to_string(&value) {
                        Ok(s) => Some(s.into_bytes()),
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                            None
                        }
                    }
                };
                if let Some(bytes) = bytes {
                    pending.insert_authored_with_enabled(script_name.clone(), bytes, enabled);
                }
            }
            if !pending.scripts.is_empty() {
                PendingScriptFields::register(world);
                world.add_component(entity, pending);
            }
        }
    }
    // Without the `scripting` feature there is nothing to stage script tables
    // into; surface the dropped data instead of silently discarding it.
    #[cfg(not(feature = "scripting"))]
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            warnings.push(format!(
                "Node {} has script tables, but this build has no scripting support; scripts were ignored",
                node.id
            ));
        }
    }

    // Propagate transforms. 2D and 3D operate on disjoint archetypes; running
    // both is safe and required when a single file mixes 2D and 3D root nodes.
    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();

    for warning in &warnings {
        eprintln!("[node] warning: {}", warning);
    }

    Ok(NodeInstantiationResult {
        load: NodeLoadResult {
            node_id: node_file.header.id,
            node_name: node_file.header.name,
            root_entities,
            all_entities,
        },
        source_entities: uuid_to_entity,
    })
}
