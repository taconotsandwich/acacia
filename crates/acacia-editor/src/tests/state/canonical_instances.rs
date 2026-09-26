use super::*;

/// Asset ids matching the model importer's crate.glb output, so the fixture
/// reads like a real imported fragment.
const CRATE_MESH_ID: &str = "990ef482-2d1a-4ff5-84fc-a09bddabea6b";
const CRATE_MATERIAL_ID: &str = "52d74c62-2e51-5b92-8684-17553021712c";
const KNOB_MESH_ID: &str = "3c575f4b-7389-5f6e-8387-6db842f51670";
const KNOB_MATERIAL_ID: &str = "072fdefe-2f29-535f-bc10-405bf04ed9d9";

/// Encode one component entry in the canonical storage form the model
/// importer's emitter writes (`node_build.rs::stable_component_payload`):
/// the entry key is the descriptor id and the payload is a `fields` table
/// keyed by stable field ids.
fn canonical_component_entry(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> (String, acacia_binary::Value) {
    let key = DescriptorKey::new(component_key).expect("valid component key");
    let mut encoded = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded),
    );
    (
        key.descriptor_id().to_string(),
        acacia_binary::Value::Table(payload),
    )
}

/// The MeshFilter3D/MeshRenderer3D descriptors exactly as the render package
/// registers them (`mesh_filter_serde.rs` / `mesh_renderer_serde.rs`), so the
/// manifest ids match what `canonical_component_entry` derives from the keys.
fn render3d_component_manifest() -> DescriptorManifest {
    let mut mesh_filter = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.render3d.MeshFilter3D").unwrap(),
        "MeshFilter3D",
        "MeshFilter3D",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    mesh_filter.fields.push(acacia_api_desc::field_descriptor!(
        "Mesh",
        "Mesh",
        FieldType::AssetRef { asset_type: None },
    ));

    let mut mesh_renderer = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.render3d.MeshRenderer3D").unwrap(),
        "MeshRenderer3D",
        "MeshRenderer3D",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    mesh_renderer
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "Material",
            "Material",
            FieldType::AssetRef { asset_type: None },
        ));
    mesh_renderer
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "Enabled",
            "Enabled",
            FieldType::Bool
        ));
    mesh_renderer
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "SortLayer",
            "Sort Layer",
            FieldType::U32,
        ));
    mesh_renderer
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "SortOrder",
            "Sort Order",
            FieldType::U32,
        ));
    mesh_renderer
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "CastsShadows",
            "Casts Shadows",
            FieldType::Bool,
        ));

    let mut manifest = DescriptorManifest::new();
    manifest.components.push(mesh_filter);
    manifest.components.push(mesh_renderer);
    manifest
}

fn canonical_mesh_components(mesh_id: &str, material_id: &str) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    let (filter_key, filter_payload) = canonical_component_entry(
        "acacia.render3d.MeshFilter3D",
        &[("Mesh", acacia_binary::Value::String(mesh_id.to_string()))],
    );
    components.insert(filter_key, filter_payload);
    let (renderer_key, renderer_payload) = canonical_component_entry(
        "acacia.render3d.MeshRenderer3D",
        &[
            (
                "Material",
                acacia_binary::Value::String(material_id.to_string()),
            ),
            ("Enabled", acacia_binary::Value::Boolean(true)),
            ("SortLayer", acacia_binary::Value::Integer(0)),
            ("SortOrder", acacia_binary::Value::Integer(0)),
            ("CastsShadows", acacia_binary::Value::Boolean(true)),
        ],
    );
    components.insert(renderer_key, renderer_payload);
    components
}

/// A minimal imported-model fragment shaped like real emitter output: a bare
/// root node plus mesh-bearing descendants whose components are stored in
/// canonical form. Mirrors crate.glb (Crate cube with a Knob sphere child).
fn imported_fragment_node_file() -> NodeFile {
    let node_3d =
        |id: u128, name: &str, parent: Option<u128>, components: acacia_binary::Table| NodeData {
            id: Uuid::from_u128(id),
            name: name.into(),
            order: 0,
            parent: parent.map(Uuid::from_u128),
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        };
    let mut knob = node_3d(
        0x802,
        "Knob",
        Some(0x801),
        canonical_mesh_components(KNOB_MESH_ID, KNOB_MATERIAL_ID),
    );
    knob.transform_3d = Some(TransformData3D {
        position: [0.0, 1.0, 0.0],
        ..TransformData3D::default()
    });
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x800),
            name: "crate".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x810, "crate", None, acacia_binary::Table::new()),
            node_3d(
                0x801,
                "Crate",
                Some(0x810),
                canonical_mesh_components(CRATE_MESH_ID, CRATE_MATERIAL_ID),
            ),
            knob,
        ],
    }
}

fn imported_fragment_instance(id: &str, path: &str) -> Node {
    let mut node = Node::new(id, "crate");
    node.instance = Some(path.to_string());
    node
}

#[test]
fn imported_fragment_canonical_components_show_field_values_in_inspector() {
    let path = "dropped/crate.glb#node.acacia";
    let instance_id = Uuid::from_u128(0xF10).to_string();

    let mut state = EditorState::default();
    state.set_component_manifest(render3d_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), imported_fragment_node_file());
    attach_world_document(&mut state);
    state.set_nodes(vec![imported_fragment_instance(&instance_id, path)]);

    for (name, mesh_id, material_id) in [
        ("Crate", CRATE_MESH_ID, CRATE_MATERIAL_ID),
        ("Knob", KNOB_MESH_ID, KNOB_MATERIAL_ID),
    ] {
        let member_id = state
            .expanded_nodes()
            .iter()
            .find(|node| node.name == name)
            .unwrap_or_else(|| panic!("{name} expands from the fragment"))
            .id
            .clone();
        state.select_node(&member_id);
        let snapshot = state.snapshot();
        let mesh_row = snapshot
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "Mesh")
            .unwrap_or_else(|| panic!("{name} shows a MeshFilter3D Mesh row"));
        assert_eq!(
            mesh_row.value, mesh_id,
            "{name} Mesh shows the fragment's mesh id, not a default"
        );
        assert!(
            !mesh_row.is_overridden,
            "{name} Mesh matches the fragment baseline"
        );
        let material_row = snapshot
            .inspector_fields
            .iter()
            .find(|field| field.field_key == "Material")
            .unwrap_or_else(|| panic!("{name} shows a MeshRenderer3D Material row"));
        assert_eq!(
            material_row.value, material_id,
            "{name} Material shows the fragment's material id, not a default"
        );
        assert!(
            !material_row.is_overridden,
            "{name} Material matches the fragment baseline"
        );
    }
}

#[test]
fn canonical_fragment_override_round_trips_in_canonical_encoding() {
    let path = "dropped/crate.glb#node.acacia";
    let fragment = imported_fragment_node_file();
    let instance_id = Uuid::from_u128(0xF11).to_string();

    let mut state = EditorState::default();
    state.set_component_manifest(render3d_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), fragment.clone());
    attach_world_document(&mut state);
    state.set_nodes(vec![imported_fragment_instance(&instance_id, path)]);

    let knob_id = state
        .expanded_nodes()
        .iter()
        .find(|node| node.name == "Knob")
        .expect("Knob expands from the fragment")
        .id
        .clone();
    state.select_node(&knob_id);

    // Writing the baseline value back records no delta (decoded baseline compare).
    state
        .set_selected_node_component_field("MeshRenderer3D", "Material", KNOB_MATERIAL_ID)
        .unwrap();
    assert!(
        state.nodes[0].overrides.is_none(),
        "writing the baseline value records no delta"
    );

    let new_material = "5ca19a6e-1234-4abc-8000-0000deadbeef";
    state
        .set_selected_node_component_field("MeshRenderer3D", "Material", new_material)
        .unwrap();

    // The recorded delta must use the fragment's canonical encoding
    // (components.<descriptor-id>.fields.<field-id>) so the engine's deep
    // merge lands it inside the canonical payload, not next to it.
    let renderer_key = DescriptorKey::new("acacia.render3d.MeshRenderer3D").unwrap();
    let material_field_id = FieldId::from_component_field(&renderer_key, "Material").to_string();
    let overrides = state.nodes[0]
        .overrides
        .as_ref()
        .expect("override delta recorded");
    let delta_fields = overrides
        .get("nodes")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|nodes| nodes.get(&Uuid::from_u128(0x802).to_string()))
        .and_then(acacia_binary::Value::as_table)
        .and_then(|node| node.get("components"))
        .and_then(acacia_binary::Value::as_table)
        .and_then(|components| components.get(&renderer_key.descriptor_id().to_string()))
        .and_then(acacia_binary::Value::as_table)
        .and_then(|component| component.get(acacia_node::file::COMPONENT_FIELDS_FIELD))
        .and_then(acacia_binary::Value::as_table)
        .expect("delta stored as components.<descriptor-id>.fields");
    assert_eq!(
        delta_fields
            .get(&material_field_id)
            .and_then(acacia_binary::Value::as_str),
        Some(new_material),
        "delta keyed by the stable field id"
    );

    // Engine expansion of the authored world yields a pure canonical payload
    // with the override merged in.
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0xBBB),
            name: "world".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![state.nodes[0].to_node_data().unwrap()],
    };
    let (expanded, _metas) =
        acacia_node::expand_all_instances(world, &mut CloneResolver(fragment)).unwrap();
    let knob = expanded
        .nodes
        .iter()
        .find(|node| node.name == "Knob".into())
        .expect("engine expands Knob");
    let storage_key = renderer_key.descriptor_id().to_string();
    let payload = knob
        .components
        .get(&storage_key)
        .expect("merged component keeps its canonical storage key");
    let payload = acacia_node::file::try_decode_component_payload(&storage_key, payload)
        .expect("merged payload still decodes as a canonical payload");
    let renderer_descriptor = render3d_component_manifest()
        .components
        .into_iter()
        .find(|descriptor| descriptor.name == "MeshRenderer3D")
        .unwrap();
    let decoded = acacia_node::file::decode_component_fields(&renderer_descriptor, &payload.fields)
        .expect("merged field ids stay manifest-mappable");
    assert_eq!(
        decoded
            .get("Material")
            .and_then(acacia_binary::Value::as_str),
        Some(new_material),
        "engine expansion carries the overridden material"
    );

    // Revert removes the canonical delta entirely.
    state
        .revert_instance_property(&knob_id, "MeshRenderer3D", "Material")
        .unwrap();
    assert!(
        state.nodes[0].overrides.is_none(),
        "revert prunes the canonical delta"
    );
}

#[test]
fn apply_node_asset_overrides_updates_node_asset_and_clears_instance_delta() {
    let path = "node_asset://typed";
    let instance_id = Uuid::from_u128(0xF00).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![instance_node(&instance_id, path, Some(50.0))]);
    state.select_node(&instance_id);

    let (resolved_path, node_asset) = state
        .applied_node_asset_file_for_instance(&instance_id)
        .expect("instance overrides merge into source node_asset");
    assert_eq!(resolved_path, path);
    let component = node_asset.nodes[0].components["TypedSample"]
        .as_table()
        .expect("typed component table");
    assert_eq!(component["gain"].as_float(), Some(50.0));

    state
        .finish_apply_node_asset_overrides(&instance_id, resolved_path, node_asset)
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());

    let snapshot = state.snapshot();
    let gain = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .expect("gain row");
    assert_eq!(gain.value, "50.000");
    assert!(!gain.is_overridden);
}

#[test]
fn set_transform_on_node_asset_child_records_transform_override() {
    let path = "node_asset://typed-child";
    let instance_uuid = Uuid::from_u128(0xF02);
    let instance_id = instance_uuid.to_string();
    let child_source_id = Uuid::from_u128(0x702);
    let child_id = acacia_node::remap_descendant_id(instance_uuid, child_source_id).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file_with_child(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![instance_node(&instance_id, path, None)]);
    state.select_node(&child_id);

    state
        .set_node_transform(
            &child_id,
            [2.0, 3.0, 4.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
        )
        .unwrap();

    let child = state
        .expanded_nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("expanded child");
    assert_eq!(child.position, [2.0, 3.0, 4.0]);
    let overrides = state.nodes[0]
        .overrides
        .as_ref()
        .expect("transform override delta");
    let transform = overrides["nodes"][child_source_id.to_string().as_str()]["transform_3d"]
        .as_table()
        .expect("child transform override");
    assert_eq!(
        transform["position"].as_array().expect("position"),
        &vec![
            acacia_binary::Value::Float(2.0),
            acacia_binary::Value::Float(3.0),
            acacia_binary::Value::Float(4.0),
        ]
    );
}

#[test]
fn apply_node_asset_overrides_merges_child_transform_delta() {
    let path = "node_asset://typed-child";
    let instance_uuid = Uuid::from_u128(0xF03);
    let instance_id = instance_uuid.to_string();
    let child_source_id = Uuid::from_u128(0x702);
    let child_id = acacia_node::remap_descendant_id(instance_uuid, child_source_id).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file_with_child(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![instance_node(&instance_id, path, None)]);

    state
        .set_node_transform_field(&child_id, "position", "5, 6, 7")
        .unwrap();
    let (_resolved_path, node_asset) = state
        .applied_node_asset_file_for_instance(&child_id)
        .expect("child transform override applies to source node_asset");
    let child = node_asset
        .nodes
        .iter()
        .find(|node| node.id == child_source_id)
        .expect("node_asset child");
    assert_eq!(
        child.transform_3d.as_ref().expect("3d transform").position,
        [5.0, 6.0, 7.0]
    );
}

#[test]
fn unpack_node_instance_replaces_link_with_expanded_nodes() {
    let path = "node_asset://typed";
    let instance_id = Uuid::from_u128(0xF01).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![instance_node(&instance_id, path, Some(50.0))]);
    state.select_node(&instance_id);

    state.unpack_node_instance(&instance_id).unwrap();

    assert_eq!(state.nodes.len(), 1);
    let unpacked = &state.nodes[0];
    assert_eq!(unpacked.id, instance_id);
    assert!(unpacked.instance.is_none());
    assert!(unpacked.overrides.is_none());
    let component = unpacked.components["TypedSample"]
        .as_table()
        .expect("typed component table");
    assert_eq!(component["gain"].as_float(), Some(50.0));
    assert_eq!(state.snapshot().selected_node_id, instance_id);
}

#[test]
fn instantiate_under_explicit_parent_lands_the_subtree_and_undo_removes_it() {
    // Drag-drop onto a hierarchy node parents the new instance under that
    // node as ONE undoable command. Set up a host node in the world, then
    // instantiate the node_asset beneath it.
    let path = "node_asset://typed";
    let parent_id = Uuid::from_u128(0xABC).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(&parent_id, "Host")]);

    let undo_label_before = state.snapshot().undo_label;
    let id = state
        .instantiate_node_asset(path, Some(parent_id.clone()))
        .expect("instantiate under an existing parent succeeds");

    // The new instance lives in the world, parented under the drop target.
    let instance = state
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("new instance present in the world");
    assert_eq!(
        instance.parent_id.as_deref(),
        Some(parent_id.as_str()),
        "instance is parented under the drop target node"
    );
    assert_eq!(
        instance.instance.as_deref(),
        Some(path),
        "instance references the node asset it was created from"
    );

    // It is a single undo step: one undo removes the instance entirely and
    // restores the lone host node.
    let after_undo_label = state.snapshot().undo_label;
    assert_ne!(
        after_undo_label, undo_label_before,
        "instantiate pushed exactly one history entry"
    );
    state.undo();
    assert!(
        !state.nodes.iter().any(|node| node.id == id),
        "undo removes the instantiated subtree entirely"
    );
    assert!(
        state.nodes.iter().any(|node| node.id == parent_id),
        "the host node survives the undo"
    );
}

#[path = "canonical_section_enable.rs"]
mod section_enable;
