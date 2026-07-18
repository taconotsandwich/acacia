fn load_parsed(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    instance_meta: Option<Vec<crate::node_instance::InstanceRootMeta>>,
) -> Result<NodeLoadResult, NodeError> {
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
    // Validate UUID uniqueness within the file before spawning anything.
    validate_unique_node_ids(&node_file.nodes)?;

    // Check for UUID collisions with entities already in the world.
    for node in &node_file.nodes {
        if world.lookup_by_id(node.id).is_some() {
            return Err(NodeError::DuplicateUuid(node.id));
        }
    }
    validate_parent_refs(&node_file.nodes)?;

    // Resolve the authoritative per-node dimension from the required
    // `dimension` key and reject strict-hierarchy edge violations. Runs after
    // `validate_parent_refs` so all parent UUIDs are known to resolve in the
    // dimension map.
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

    if instance_meta.is_none() {
        if let Some(instance_path) = node_file
            .nodes
            .iter()
            .find_map(|node| node.instance.as_ref())
        {
            return Err(NodeError::InstanceResolverRequired(instance_path.clone()));
        }
    }

    // First pass: spawn entities and assign UUIDs.
    for node in &sorted_nodes {
        let entity = world.spawn();
        world.assign_specific_id(entity, node.id);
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

        // Stamp the authoritative dimension marker from the resolved map and
        // attach the matching transform component(s): 3D gets LocalTransform3D,
        // 2D gets LocalTransform2D, general gets none (a general node carries no
        // transform of any kind, forever).
        let dimension = dims[&node.id];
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
                let local_transform = match local_transform_from_data(node.id, &t3) {
                    Ok(local_transform) => local_transform,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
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

    // A world document must have at least one root node. Reusable node assets
    // keep their stricter single-root gate in `instantiate_node_file_internal`.
    if root_entities.is_empty() {
        despawn_entities(world, &all_entities);
        return Err(NodeError::InvalidRootCount(root_entities.len()));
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
                    match toml::to_string(value) {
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
                let fields = script_fields_without_metadata(script_table);
                let bytes = if crate::node_instance::is_native_script_name(script_name) {
                    // Native (Rust) fields are staged as the same compact TLV the
                    // packer produces, so attach never parses TOML for them.
                    Some(acacia_scripting_core::field_tlv::encode_toml_table(&fields))
                } else {
                    match toml::to_string(&fields) {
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

    // Fifth pass: restore node instance metadata.
    if let Some(metas) = &instance_meta {
        // Attach NodeInstance on each instance root and NodeInstanceSource on
        // every expanded member.
        if !metas.is_empty() {
            NodeInstance::register(world);
            NodeInstanceSource::register(world);
        }
        for meta in metas {
            let root_entity = match spawned_entity(&uuid_to_entity, meta.instance_root_id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            world.add_component(
                root_entity,
                NodeInstance {
                    source_path: meta.source_path.clone(),
                },
            );
            for member in &meta.members {
                let entity = match spawned_entity(&uuid_to_entity, member.expanded_id) {
                    Ok(entity) => entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.add_component(
                    entity,
                    NodeInstanceSource {
                        source_path: member.source_path.clone(),
                        source_node: member.source_node_id,
                        instance_root: root_entity,
                    },
                );
            }
            warnings.extend(meta.warnings.iter().cloned());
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

    Ok(NodeLoadResult {
        node_id: node_file.header.id,
        node_name: node_file.header.name,
        root_entities,
        all_entities,
    })
}
