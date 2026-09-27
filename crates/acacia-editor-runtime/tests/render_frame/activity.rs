use super::*;
use acacia_binary::{Table, Value};

fn component<'a>(world: &'a mut NodeFile, node: &str, kind: &str) -> &'a mut Table {
    world
        .nodes
        .iter_mut()
        .find(|entry| entry.name.as_ref() == node)
        .expect("fixture node")
        .components
        .entry(kind.to_owned())
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .expect("component table")
}

#[test]
fn authored_activity_and_layers_control_rendered_geometry() {
    let _serial = one_render_at_a_time();
    let output = tempfile::tempdir().expect("render output directory");
    let mut baseline: NodeFile = toml::from_str(CUBE_SCENE).expect("cube fixture");
    let mut parent = baseline.nodes[0].clone();
    parent.id = "00000000-0000-0000-0000-0000000000d3"
        .parse()
        .expect("parent id");
    parent.name = "BoxParent".into();
    parent.parent = Some(baseline.nodes[0].id);
    baseline
        .nodes
        .iter_mut()
        .find(|node| node.name.as_ref() == "Box")
        .expect("box node")
        .parent = Some(parent.id);
    baseline.nodes.push(parent);
    component(&mut baseline, "Camera", "Camera3D")
        .insert("CullingMask".to_owned(), Value::Integer(1 << 31));
    component(&mut baseline, "Box", "RenderLayers")
        .insert("mask".to_owned(), Value::Integer(1 << 31));

    let mut cases = vec![("matching-high-bit", baseline.clone(), true)];
    for (label, mask, visible) in [
        ("zero-membership", 0, false),
        ("disjoint-membership", 1, false),
        ("all-memberships", u32::MAX, true),
    ] {
        let mut world = baseline.clone();
        component(&mut world, "Box", "RenderLayers")
            .insert("mask".to_owned(), Value::Integer(i64::from(mask)));
        cases.push((label, world, visible));
    }
    for node in ["Box", "BoxParent", "World", "Camera"] {
        let mut world = baseline.clone();
        component(&mut world, node, "acacia.core.Disabled");
        cases.push((node, world, false));
    }
    for (node, kind) in [
        ("Box", "MeshRenderer3D"),
        ("Box", "MeshFilter3D"),
        ("Box", "RenderLayers"),
        ("Camera", "Camera3D"),
    ] {
        let mut world = baseline.clone();
        acacia_node::set_component_table_enabled(component(&mut world, node, kind), false);
        cases.push((kind, world.clone(), false));
        acacia_node::set_component_table_enabled(component(&mut world, node, kind), true);
        cases.push((kind, world, true));
    }
    let mut default_layer = baseline.clone();
    acacia_node::set_component_table_enabled(
        component(&mut default_layer, "Box", "RenderLayers"),
        false,
    );
    component(&mut default_layer, "Camera", "Camera3D")
        .insert("CullingMask".to_owned(), Value::Integer(1));
    cases.push((
        "disabled-layer-uses-default-membership",
        default_layer,
        true,
    ));

    for (index, (label, world, visible)) in cases.into_iter().enumerate() {
        let path = output.path().join(format!("{index}-{label}.png"));
        let mut backend = RuntimePlayBackend::new();
        let frame = match backend.render_frame(&world, Path::new("."), 96, 96, &path) {
            Ok(frame) => frame,
            Err(err) if skip_if_no_gpu(&err) => return,
            Err(err) => panic!("{label}: {err}"),
        };
        assert_eq!(
            frame.non_blank, visible,
            "{label}: rendered geometry visibility"
        );
    }
}
