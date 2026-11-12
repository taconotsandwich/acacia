/// Instantiate a reusable node asset from a TOML string into a World.
///
/// Unlike `load_node`, each entity receives a fresh UUID (via `assign_id`)
/// so the same source node asset can be instantiated multiple times without collisions.
/// An optional root placement overrides the transform of the root entity.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn instantiate_node_asset(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
) -> Result<NodeLoadResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_placement, None)
        .map(|result| result.load)
}

pub fn instantiate_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_placement: Option<NodeRootPlacement>,
) -> Result<NodeLoadResult, NodeError> {
    // No raw TOML on this path, so explicit-3d presence is unavailable;
    // disagreement detection that depends on an explicit `[node.transform_3d]`
    // table cannot run for a caller that hands us an already-parsed file.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        NodeInstantiationOptions {
            root_placement,
            ..Default::default()
        },
    )
    .map(|result| result.load)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn instantiate_node_asset_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_placement, source_path)
}

pub fn instantiate_node_file_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    options: NodeInstantiationOptions<'_>,
) -> Result<NodeInstantiationResult, NodeError> {
    // See `instantiate_node_file`: no raw TOML, so no explicit-3d presence set.
    instantiate_node_file_internal(world, registry, node_file.clone(), &HashSet::new(), options)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn instantiate_node_asset_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    instantiate_node_file_internal(
        world,
        registry,
        node_file,
        &explicit_3d,
        NodeInstantiationOptions {
            root_placement,
            source_path,
            ..Default::default()
        },
    )
}

fn instantiate_node_file_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    options: NodeInstantiationOptions<'_>,
) -> Result<NodeInstantiationResult, NodeError> {
    let NodeInstantiationOptions {
        asset_id,
        root_placement,
        source_path,
        targets,
    } = options;
    #[cfg(feature = "managed-scripting")]
    let mut node_file = {
        let mut node_file = node_file;
        if let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        {
            crate::node_instance::normalize_node_file_script_fields(&mut node_file, &field_map)?;
        }
        node_file
    };
    #[cfg(not(feature = "managed-scripting"))]
    let mut node_file = node_file;

    crate::policy::apply_node_load_policy(world, &mut node_file);

    #[cfg(feature = "managed-scripting")]
    let mut reference_tables = prepare_reference_tables(world, registry, &mut node_file.nodes)?;
    #[cfg(not(feature = "managed-scripting"))]
    reject_reference_tables_without_scripting(&node_file.nodes)?;
    validate_script_tables(&node_file.nodes)?;
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    // Resolve authoritative per-node dimensions and reject strict-hierarchy edge
    // violations, so reusable node assets respect the same invariant as raw file
    // loads.
    let dims = resolve_node_dimensions(&node_file, explicit_3d)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;
    let root_count = node_file
        .nodes
        .iter()
        .filter(|node| node.parent.is_none())
        .count();
    if root_count != 1 {
        return Err(NodeError::InvalidRootCount(root_count));
    }
    if let Some(targets) = targets {
        validate_instantiation_targets(world, &node_file.nodes, targets)?;
    }

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    let mut root_entities = Vec::new();
    #[cfg(feature = "scripting")]
    let warnings: Vec<String> = missing_managed_script_warnings(world, &node_file.nodes);
    #[cfg(not(feature = "scripting"))]
    let warnings: Vec<String> = Vec::new();

    // First pass: spawn entities and assign fresh UUIDs.
    for node in &sorted_nodes {
        let entity = match targets {
            Some(targets) => {
                let entity = targets[&node.id];
                world.flush_reserved_entity(entity);
                entity
            }
            None => world.spawn(),
        };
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
        // attach matching transform components. General nodes carry no transform.
        let dimension = dims[&node.id];

        if is_root {
            let placement_matches = match root_placement {
                None => true,
                #[cfg(feature = "dimension-2d")]
                Some(NodeRootPlacement::D2(_)) => dimension == NodeDimension::D2,
                #[cfg(feature = "dimension-3d")]
                Some(NodeRootPlacement::D3(_)) => dimension == NodeDimension::D3,
            };
            if !placement_matches {
                despawn_entities(world, &all_entities);
                return Err(NodeError::InvalidRootPlacement {
                    node: node.id,
                    root_kind: dimension.as_serialized_key().to_string(),
                });
            }
        }

        world.register_clonable_component::<NodeDimension>("NodeDimension");
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::General => {}
            NodeDimension::D2 => {
                #[cfg(feature = "dimension-2d")]
                {
                    let t2 = node.transform_2d.clone().unwrap_or_default();
                    let local_2d = if is_root {
                        match root_placement {
                            Some(NodeRootPlacement::D2(transform)) => {
                                match validate_root_transform_2d_override(node.id, transform) {
                                    Ok(transform) => transform,
                                    Err(err) => {
                                        despawn_entities(world, &all_entities);
                                        return Err(err);
                                    }
                                }
                            }
                            #[cfg(feature = "dimension-3d")]
                            Some(NodeRootPlacement::D3(_)) => {
                                unreachable!("placement was validated")
                            }
                            None => match local_transform_2d_from_data(node.id, &t2) {
                                Ok(local) => local,
                                Err(err) => {
                                    despawn_entities(world, &all_entities);
                                    return Err(err);
                                }
                            },
                        }
                    } else {
                        match local_transform_2d_from_data(node.id, &t2) {
                            Ok(local) => local,
                            Err(err) => {
                                despawn_entities(world, &all_entities);
                                return Err(err);
                            }
                        }
                    };
                    world.register_clonable_component::<LocalTransform2D>("LocalTransform2D");
                    world.add_component(entity, local_2d);
                }
                #[cfg(not(feature = "dimension-2d"))]
                {
                    unreachable!("dimension support is validated before entities are spawned");
                }
            }
            NodeDimension::D3 => {
                #[cfg(feature = "dimension-3d")]
                {
                    let t3 = node.transform_3d.clone().unwrap_or_default();
                    let local_transform = if is_root {
                        if let Some(NodeRootPlacement::D3(transform)) = root_placement {
                            match validate_root_transform_override(node.id, transform) {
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
                    world.register_clonable_component::<LocalTransform3D>("LocalTransform3D");
                    world.add_component(entity, local_transform);
                }
                #[cfg(not(feature = "dimension-3d"))]
                {
                    unreachable!("dimension support is validated before entities are spawned");
                }
            }
        }

        Name::register(world);
        if let Err(err) = validate_node_name(node.id, &node.name) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
        if !node.name.is_empty() {
            world.add_component(entity, Name::new(node.name.to_string()));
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

    if source_path.is_some() || asset_id.is_some() {
        let source_path = source_path.unwrap_or_default();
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
                    asset_id,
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
    #[cfg(feature = "managed-scripting")]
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
                let script_table = value
                    .as_table()
                    .expect("script tables were validated before spawning");
                let enabled = component_table_enabled(script_table);
                let mut value =
                    acacia_binary::Value::Table(component_fields_without_metadata(script_table));
                if let Err(err) = remap_node_ref_fields(
                    world,
                    node.id,
                    script_name,
                    &mut value,
                    &authoring_to_new,
                ) {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
                let payload = match acacia_binary::binary_value::encode(&value) {
                    Ok(payload) => payload,
                    Err(error) => {
                        despawn_entities(world, &all_entities);
                        return Err(NodeError::ScriptFieldNormalization {
                            script: script_name.clone(),
                            message: format!("fields cannot be encoded: {error}"),
                        });
                    }
                };
                pending.insert_authored_fields_with_enabled(script_name.clone(), payload, enabled);
            }
            if !pending.scripts.is_empty() {
                PendingScriptFields::register(world);
                world.add_component(entity, pending);
            }
        }
    }
    // Propagate transforms. 2D and 3D operate on disjoint archetypes; running
    // both is safe and required when a single file mixes 2D and 3D root nodes.
    world.propagate_active_hierarchy();
    #[cfg(feature = "dimension-3d")]
    world.propagate_transforms_3d();
    #[cfg(feature = "dimension-2d")]
    world.propagate_transforms_2d();

    for warning in &warnings {
        tracing::warn!("{warning}");
    }

    Ok(NodeInstantiationResult {
        load: NodeLoadResult {
            node_id: node_file.header.id,
            node_name: node_file.header.name,
            root_entities,
            all_entities,
            warnings,
        },
        source_entities: uuid_to_entity,
    })
}
