use super::*;
use acacia_node::{
    NodeData, NodeDimension, NodeError, NodeFile, NodeHeader, NodeInstanceResolver, NodeSettings,
    TransformData3D, expand_all_instances,
};
use uuid::Uuid;

#[test]
fn packed_node_decodes_with_hierarchy_and_component_refs() {
    let doc = rigged_document();
    let Emitted {
        _output,
        asset_id,
        output_dir,
        result,
    } = emit(&doc, &no_lod_settings());

    let node_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("node.acacia"))
        .expect("node output");

    // Importers write each output directly beneath the output directory supplied
    // by the execution protocol.
    let node_id = AssetId::subasset(asset_id, "node.acacia");
    assert_eq!(node_output.asset_id, node_id);
    assert_eq!(
        std::path::Path::new(&node_output.output_path),
        output_dir.join(format!("{node_id}.acaciadata")),
        "node.acacia bytes must be written beneath the request output directory"
    );

    // Format contract: importer output is the exact packed representation that
    // runtime loading consumes. Node-instance expansion still validates the
    // required dimension on every decoded node.
    let bytes = std::fs::read(&node_output.output_path).unwrap();
    let file = read_binary(&bytes).unwrap();
    let dimensions = acacia_node::load::resolve_typed_node_dimensions(&file)
        .expect("emitted node bytes must pass canonical dimension validation");
    assert!(
        file.nodes
            .iter()
            .all(|node| dimensions[&node.id] == NodeDimension::D3),
        "every node the model emitter produces is 3D content"
    );

    // Root plus the two model nodes.
    assert_eq!(file.nodes.len(), 3);
    let root = &file.nodes[0];
    assert_eq!(root.parent, None);
    assert_eq!(&*root.name, "Hero");
    assert!(
        file.nodes[1..]
            .iter()
            .all(|node| node.parent == Some(root.id))
    );

    let component_id = |key: &str| DescriptorKey::new(key).unwrap().descriptor_id().to_string();
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.Animator3D"))
    );
    let animator_key = DescriptorKey::new("acacia.animation.Animator3D").unwrap();
    let graph_field = FieldId::from_component_field(&animator_key, "Graph").to_string();
    assert_eq!(
        root.components[&animator_key.descriptor_id().to_string()]
            [acacia_node::file::COMPONENT_FIELDS_FIELD][graph_field.as_str()]
        .as_str(),
        Some(AssetId::NIL.to_string().as_str()),
        "importing a model must not auto-play its first clip"
    );
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.PoseOutput"))
    );
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.SkeletonRef"))
    );
    let mesh_a = file
        .nodes
        .iter()
        .find(|node| &*node.name == "MeshA")
        .unwrap();
    assert!(
        mesh_a
            .components
            .contains_key(&component_id("acacia.animation.TransformAnimationTarget3D"))
    );
    assert!(
        !mesh_a
            .components
            .contains_key(&component_id("acacia.animation.Animator3D"))
    );

    // The generated node references its mesh, material, skeleton, skin, and
    // morph assets (collected by the emitter as node dependencies). It does not
    // depend on the generated graph, because imported nodes leave it unassigned
    // and stay in the rest pose.
    let deps = &node_output.dependencies;
    assert!(deps.contains(&asset_id)); // mesh 0 is the primary asset id
    assert!(deps.contains(&AssetId::subasset(asset_id, "mesh/1.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "material/0.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "skeleton.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "skin/0.acaciadata")));
    assert!(!deps.contains(&AssetId::subasset(asset_id, "animation/graph.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "morph/0.acaciadata")));
}

/// Exact fragment-to-output mapping used by this emitter integration test.
/// Imported nodes have one representation, so the resolver only decodes the
/// packed bytes at the registered output path.
struct FragmentResolver {
    output_path: std::path::PathBuf,
    fragment_path: String,
}

impl NodeInstanceResolver for FragmentResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if source_path != self.fragment_path {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("unknown imported node fragment '{source_path}'"),
            )));
        }
        let bytes = std::fs::read(&self.output_path)?;
        read_binary(&bytes)
    }
}

/// End-to-end at the expansion level: emit a model, resolve its packed
/// `#node.acacia` output, and expand a world's instance node.
#[test]
fn emitted_node_fragment_expands_through_instance_expansion() {
    let output = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let ctx = execute_request(asset_id, output.path());
    let doc = rigged_document();
    let result = emit_model(&ctx, &doc, &no_lod_settings(), &PassthroughEncoder).unwrap();
    let node_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("node.acacia"))
        .expect("node output");

    let fragment_path = "assets/imported/hero/Hero.fbx#node.acacia";
    let mut resolver = FragmentResolver {
        output_path: std::path::PathBuf::from(&node_output.output_path),
        fragment_path: fragment_path.to_string(),
    };

    // A world file whose single node instances the imported model's fragment.
    let instance_root = Uuid::from_u128(1);
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(2),
            name: "world".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: instance_root,
            name: "hero".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: Some(fragment_path.into()),
            overrides: None,
        }],
    };

    let (expanded, metas) = expand_all_instances(world, &mut resolver)
        .expect("an emitted model fragment must expand as a node instance");

    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].instance_root_id, instance_root);
    assert_eq!(metas[0].source_path, fragment_path);

    // The instance node is replaced by the emitted subtree: the synthesized
    // root plus the two model nodes.
    assert_eq!(expanded.nodes.len(), 3);
    let names: Vec<&str> = expanded.nodes.iter().map(|node| &*node.name).collect();
    assert!(names.contains(&"MeshA"));
    assert!(names.contains(&"MeshB"));
}
