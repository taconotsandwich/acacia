fn component_identity(_component_name: &str, payload: &DecodedComponentPayload) -> String {
    payload.descriptor_id.to_string()
}

fn resolve_component_for_payload<'a>(
    registry: &'a NodeComponentRegistry,
    component_name: &str,
    payload: &DecodedComponentPayload,
) -> Result<&'a NodeComponentDescriptor, NodeError> {
    if let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) {
        return Ok(descriptor);
    }
    Err(NodeError::UnknownComponent(component_identity(
        component_name,
        payload,
    )))
}

fn deserialize_node_components(
    world: &mut World,
    registry: &NodeComponentRegistry,
    entity: Entity,
    node: &NodeData,
) -> Result<(), NodeError> {
    for (component_name, value) in &node.components {
        // Friendly-name path: if the key matches a registered descriptor by
        // its `name` (e.g. `Camera2D`, `SpriteRenderer2D`), hand the value
        // straight to that descriptor's `deserialize_fn`. The deserialize_fn
        // expects friendly field keys (e.g. `Zoom`, `BackgroundR`) rather
        // than the stable UUID-keyed `fields` indirection. This is what
        // hand-authored `.acacia` worlds use.
        if let Some(descriptor) = registry.get_by_name(component_name) {
            (descriptor.deserialize_fn)(world, entity, value)?;
            continue;
        }

        if component_name
            .parse::<acacia_api_desc::DescriptorId>()
            .is_err()
        {
            if component_name.contains('.') {
                if let Ok(descriptor_key) = DescriptorKey::new(component_name.clone()) {
                    if let Some(descriptor) = registry.get_by_descriptor_key(&descriptor_key) {
                        (descriptor.deserialize_fn)(world, entity, value)?;
                        continue;
                    }
                }
            }

            return Err(NodeError::UnknownComponent(component_name.clone()));
        }

        // Stable descriptor-id path: the key must parse as a `DescriptorId`
        // UUID and the value must follow the `fields = { <field-id> = ... }`
        // schema. Used by the editor's serialize-out path.
        let payload = try_decode_component_payload(component_name, value).map_err(|message| {
            NodeError::ComponentDeserialize {
                component: component_name.clone(),
                message,
            }
        })?;
        let descriptor = resolve_component_for_payload(registry, component_name, &payload)?;
        let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields)
            .map_err(|message| NodeError::ComponentDeserialize {
                component: descriptor.name.to_string(),
                message,
            })?;
        (descriptor.deserialize_fn)(world, entity, &acacia_binary::Value::Table(fields))?;
    }

    Ok(())
}

/// Load a node file from a TOML string into a World.
#[cfg(any(feature = "authoring", test))]
pub fn load_node(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
) -> Result<NodeLoadResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    load_parsed(world, registry, node_file, &explicit_3d, None)
}

/// Like [`load_node`], but first expands any node instance nodes via
/// `resolver` (delta-merging their `overrides`) so instances materialize into
/// the world. Instance roots receive [`crate::NodeInstance`]; every expanded
/// member receives [`crate::NodeInstanceSource`].
#[cfg(any(feature = "authoring", test))]
pub fn load_node_with_resolver(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    resolver: &mut dyn crate::node_instance::NodeInstanceResolver,
) -> Result<NodeLoadResult, NodeError> {
    detect_transform_conflicts(toml_str)?;
    // Explicit-3d presence comes from the top-level file's raw text. Nodes
    // synthesized by instance expansion are validated by the strict instance
    // override path.
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    #[cfg(feature = "scripting")]
    let field_map = world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>();
    #[cfg(feature = "scripting")]
    let (expanded, metas) = match field_map {
        Some(field_map) => crate::node_instance::expand_all_instances_with_field_map(
            node_file, resolver, field_map,
        )?,
        None => {
            let expanded = crate::node_instance::expand_all_instances(node_file, resolver)?;
            // Only *managed* (C#) scripts need the compiled field map to expand.
            // Native (Rust) scripts carry schema-less TOML that is typed at attach
            // time from the plugin blob, so a C#-free project expands them fine.
            let has_managed_script = expanded.0.nodes.iter().any(|node| {
                node.scripts
                    .keys()
                    .any(|name| !crate::node_instance::is_native_script_name(name))
            });
            if has_managed_script {
                return Err(NodeError::ScriptFieldMapRequired);
            }
            expanded
        }
    };
    #[cfg(not(feature = "scripting"))]
    let (expanded, metas) = crate::node_instance::expand_all_instances(node_file, resolver)?;
    load_parsed(world, registry, expanded, &explicit_3d, Some(metas))
}

/// Load an already-parsed world document into `world`, preserving authored node
/// UUIDs. Unlike reusable node-asset instantiation, a world document may have
/// one or more root nodes.
pub fn load_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<NodeLoadResult, NodeError> {
    validate_node_file(node_file)?;
    let explicit_3d: HashSet<Uuid> = node_file
        .nodes
        .iter()
        .filter(|node| node.transform_3d.is_some())
        .map(|node| node.id)
        .collect();
    load_parsed(world, registry, node_file.clone(), &explicit_3d, None)
}
