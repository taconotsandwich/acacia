use super::*;

#[test]
fn imported_names_load_with_stable_ids_and_unambiguous_siblings() {
    let names = [
        "mixamorig:Hips".to_owned(),
        "mixamorig_Hips".to_owned(),
        "mixamorig/Hips".to_owned(),
        "..".to_owned(),
        "joint\nname".to_owned(),
        "骨".repeat(100),
        "Left Hand".to_owned(),
        "A\\B:*?\"<>|".to_owned(),
    ];
    let mut doc = ModelDocument::default();
    for (index, name) in names.iter().enumerate() {
        doc.push_node(
            name.clone(),
            format!("model/{index}"),
            acacia_core::NodePose3D::IDENTITY,
            None,
            NodeAttachment::None,
        );
    }
    doc.push_node(
        names[0].clone(),
        "child".to_owned(),
        acacia_core::NodePose3D::IDENTITY,
        Some(0),
        NodeAttachment::None,
    );
    let asset_id = AssetId::new();
    let mesh_ids = [AssetId::new()];
    let emit = || {
        build_node_file(
            asset_id,
            &doc,
            "hero:rig",
            &mesh_ids,
            &[],
            &HashMap::new(),
            &HashMap::new(),
            None,
        )
        .expect("emit node file")
        .expect("model output")
    };
    let bytes = emit();
    assert_eq!(bytes, emit(), "reimport preserves the generated document");
    let file = acacia_node::binary::read_binary(&bytes).expect("decode emitted nodes");
    assert_eq!(&*file.nodes[0].name, "hero_rig");
    assert_eq!(&*file.nodes[1].name, "2_mixamorig_Hips");
    assert_eq!(&*file.nodes[2].name, "mixamorig_Hips");
    assert_eq!(&*file.nodes[3].name, "3_mixamorig_Hips");
    assert_eq!(&*file.nodes[7].name, "Left Hand");
    assert_eq!(&*file.nodes.last().unwrap().name, "mixamorig_Hips");
    let sibling_names = file.nodes[1..=names.len()]
        .iter()
        .map(|node| &*node.name)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(sibling_names.len(), names.len());
    for (node, source) in file.nodes[1..].iter().zip(&doc.nodes) {
        assert_eq!(node.id, stable_node_uuid(asset_id, &source.stable_key));
    }
    assert_eq!(file.nodes.last().unwrap().parent, Some(file.nodes[1].id));

    let mut world = acacia_ecs::World::new();
    world.register_clonable_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<acacia_ecs::Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    let registry = acacia_node::NodeComponentRegistry::new();
    let loaded = acacia_node::instantiate_node_file(&mut world, &registry, &file, None)
        .expect("imported model names satisfy the real runtime loader");
    assert_eq!(loaded.all_entities.len(), file.nodes.len());
}
