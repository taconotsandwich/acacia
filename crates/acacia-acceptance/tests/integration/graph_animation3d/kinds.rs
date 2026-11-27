//! Fields, every node kind, and what an invalid graph keeps, through the graph panel.

use super::*;
use acacia_graph_editor::session::GraphEditing;

#[test]
fn a_field_chooses_a_variable_of_its_type_by_name() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let (alpha, trigger) = thread
        .handle()
        .with_session(|session| {
            let float = session.graphs_mut().create_graph_variable(Keys::TYPE_FLOAT);
            assert!(float.0.is_success(), "{}", float.0.message);
            let trigger = session
                .graphs_mut()
                .create_graph_variable(Keys::TYPE_TRIGGER);
            assert!(trigger.0.is_success(), "{}", trigger.0.message);
            let variables = session
                .graphs()
                .graph_snapshot()
                .unwrap()
                .document
                .variables;
            (variables[0].id, variables[1].id)
        })
        .unwrap();
    run_until_idle(&mut app);
    let node = created(&mut app, &thread, Keys::NODE_BLEND).id;
    let row = property_key(node, Keys::PROPERTY_ALPHA_PARAM);
    let shown = |app: &App| row_text(app, entity, "graph-items", &row, "value");
    let open = |app: &mut App| {
        let at = center(
            app,
            entity,
            item(app, entity, "graph-items", &row, "graph-property-enum"),
        );
        click_at(app, at);
    };
    let choose = |app: &mut App, option: &str| {
        let at = center(
            app,
            entity,
            item(app, entity, "graph-enum-popup", option, "graph-enum-option"),
        );
        click_at(app, at);
    };
    assert_eq!(shown(&app), "None");

    open(&mut app);
    assert!(has_item(
        &app,
        entity,
        "graph-enum-popup",
        "",
        "graph-enum-option"
    ));
    assert!(has_item(
        &app,
        entity,
        "graph-enum-popup",
        &alpha.to_string(),
        "graph-enum-option"
    ));
    assert!(
        !has_item(
            &app,
            entity,
            "graph-enum-popup",
            &trigger.to_string(),
            "graph-enum-option"
        ),
        "a float field offers no trigger"
    );
    choose(&mut app, &alpha.to_string());
    assert_eq!(
        held_value(&thread, node, Keys::PROPERTY_ALPHA_PARAM),
        Some(GraphValue::Variable(alpha))
    );
    assert_eq!(shown(&app), "Float");

    let renamed = alpha.to_string();
    thread
        .handle()
        .with_session(move |session| {
            session
                .graphs_mut()
                .rename_graph_variable(&renamed, "Alpha")
                .0
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(shown(&app), "Alpha", "the field follows the rename");

    open(&mut app);
    choose(&mut app, "");
    assert_eq!(shown(&app), "None");
    assert!(!matches!(
        held_value(&thread, node, Keys::PROPERTY_ALPHA_PARAM),
        Some(GraphValue::Variable(id)) if id != VariableId::NIL
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn an_element_field_edits_inside_its_list() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let variable = thread
        .handle()
        .with_session(|session| {
            let created = session.graphs_mut().create_graph_variable(Keys::TYPE_VEC3);
            assert!(created.0.is_success(), "{}", created.0.message);
            session
                .graphs()
                .graph_snapshot()
                .unwrap()
                .document
                .variables[0]
                .id
        })
        .unwrap();
    run_until_idle(&mut app);
    let node = created(&mut app, &thread, Keys::NODE_FULL_BODY_IK).id;
    let list = property_key(node, Keys::PROPERTY_EFFECTORS);
    let add = center(
        &app,
        entity,
        item(&app, entity, "graph-items", &list, "graph-list-add"),
    );
    click_at(&mut app, add);
    let held = |thread: &SessionThread| match held_value(thread, node, Keys::PROPERTY_EFFECTORS) {
        Some(GraphValue::List(list)) => list.values,
        held => panic!("{held:?}"),
    };
    assert_eq!(held(&thread).len(), 1);

    // The element's fields run past the canvas's fold until the view pans to them.
    thread
        .handle()
        .with_session(|session| {
            let view = session.graphs().graph_snapshot().unwrap().view;
            session
                .graphs_mut()
                .set_graph_viewport([view.pan[0], view.pan[1] - 400.0], view.zoom)
        })
        .unwrap();
    run_until_idle(&mut app);

    let row = format!("{list}\n0\ntarget_position_param");
    assert_eq!(row_text(&app, entity, "graph-items", &row, "value"), "None");
    let at = center(
        &app,
        entity,
        item(&app, entity, "graph-items", &row, "graph-property-enum"),
    );
    click_at(&mut app, at);
    let at = center(
        &app,
        entity,
        item(
            &app,
            entity,
            "graph-enum-popup",
            &variable.to_string(),
            "graph-enum-option",
        ),
    );
    click_at(&mut app, at);
    let GraphValue::Map(effector) = &held(&thread)[0] else {
        panic!("{:?}", held(&thread));
    };
    assert_eq!(
        effector.values["target_position_param"],
        GraphValue::Variable(variable)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Every kind shows a row for every field it declares and its pose wires into the
/// output.
#[test]
fn every_kind_shows_its_declared_fields_and_wires_into_the_output() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let schema = AnimationGraphSchema::new().schema();
    let port_of = |node: &GraphNode, key: &str| -> PortId {
        node.ports
            .iter()
            .find(|port| port.definition.key.as_str() == key)
            .unwrap_or_else(|| panic!("{} holds no port {key}", node.kind.key))
            .id
    };
    let output = document(&thread)
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
        .unwrap()
        .clone();
    let input = port_of(&output, Keys::PORT_OUTPUT_INPUT);
    let mut covered = 0;
    for kind in &schema.nodes {
        let key = kind.reference.key.as_str();
        if key == Keys::NODE_OUTPUT {
            continue;
        }
        covered += 1;
        let node = created(&mut app, &thread, key);
        for property in &kind.properties {
            assert!(
                has_item(
                    &app,
                    entity,
                    "graph-items",
                    &property_key(node.id, property.reference.key.as_str()),
                    "graph-property",
                ),
                "{key} shows no row for {}",
                property.reference.key
            );
        }
        let pose = node
            .ports
            .iter()
            .find(|port| port.direction == acacia_graph::PortDirection::Output)
            .unwrap_or_else(|| panic!("{key} has no pose output"))
            .id;
        let dot = |app: &App, port: PortId| {
            center(
                app,
                entity,
                item(
                    app,
                    entity,
                    "graph-items",
                    &format!("port:{port}"),
                    "graph-port-dot",
                ),
            )
        };
        let (start, end) = (dot(&app, pose), dot(&app, input));
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        let wired = document(&thread)
            .edges
            .iter()
            .any(|edge| edge.from.port == Some(pose) && edge.to.port == Some(input));
        assert!(wired, "{key} did not wire into the output");
        let removed = node.id.to_string();
        thread
            .handle()
            .with_session(move |session| {
                let result = session
                    .graphs_mut()
                    .select_graph_element_by_id("node", &removed, false);
                assert!(result.is_success(), "{}", result.message);
                let (result, _) = session.graphs_mut().delete_selected_graph_elements();
                assert!(result.is_success(), "{}", result.message);
            })
            .unwrap();
        run_until_idle(&mut app);
    }
    assert_eq!(covered, schema.nodes.len() - 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn compiled_artifacts(root: &std::path::Path) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                if bytes.starts_with(b"ACAG") {
                    found.push(bytes);
                }
            }
        }
    }
    found.sort();
    found
}

#[test]
fn an_invalid_graph_says_why_and_keeps_its_last_usable_artifact() {
    let (temp, mut app, thread, entity, _source) = fixture();
    let state = |thread: &SessionThread| {
        thread
            .handle()
            .with_session(|session| session.graphs().graph_snapshot().unwrap().import_state)
            .unwrap()
    };
    // Importing on commit, the first edit of the template compiles it.
    thread
        .handle()
        .with_session(|session| {
            let (result, _) = session.graphs_mut().create_graph_variable(Keys::TYPE_FLOAT);
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        state(&thread),
        acacia_graph_editor::graph_authoring::GraphImportState::Imported
    );
    let usable = compiled_artifacts(temp.path());
    assert_eq!(usable.len(), 1, "the template compiles");
    let status = |app: &App| text_of(app, entity, element(app, entity, "graph-status"));
    assert!(
        status(&app).contains("animation3d.missing_skeleton"),
        "{}",
        status(&app)
    );

    let edge = document(&thread).edges[0].id.to_string();
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().disconnect_graph_edge(&edge);
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    run_until_idle(&mut app);
    let footer = status(&app);
    assert!(footer.contains("animation3d."), "{footer}");
    assert!(!footer.contains("missing_skeleton"), "{footer}");
    assert!(
        matches!(
            state(&thread),
            acacia_graph_editor::graph_authoring::GraphImportState::Failed(_)
        ),
        "{:?}",
        state(&thread)
    );
    assert_eq!(
        compiled_artifacts(temp.path()),
        usable,
        "the last usable artifact stays"
    );

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(
        state(&thread),
        acacia_graph_editor::graph_authoring::GraphImportState::Imported
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn register_typed(
    temp: &tempfile::TempDir,
    thread: &SessionThread,
    relative: &'static str,
    type_name: &'static str,
) -> String {
    let path = temp.path().join("graph").join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("type = \"{type_name}\"\n")).unwrap();
    thread
        .handle()
        .with_session(move |session| {
            let registered = session.register_asset(relative);
            assert!(registered.is_success(), "{registered:?}");
            session
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == relative)
                .unwrap()
                .id
                .clone()
        })
        .unwrap()
}

/// A field's picker offers only assets of the kind its schema names.
#[test]
fn a_reference_field_offers_only_assets_of_its_kind() {
    let (temp, mut app, thread, entity, _source) = fixture();
    let retarget = register_typed(
        &temp,
        &thread,
        "assets/data/retarget.acaciadata",
        Keys::TYPE_RETARGET_MAP,
    );
    let mirror = register_typed(
        &temp,
        &thread,
        "assets/data/mirror.acaciadata",
        Keys::TYPE_MIRROR_MAP,
    );
    let database = register_typed(
        &temp,
        &thread,
        "assets/data/database.acaciadata",
        Keys::TYPE_MOTION_DATABASE,
    );
    run_until_idle(&mut app);
    let all = [&retarget, &mirror, &database];
    for (kind, property, offered) in [
        (Keys::NODE_PLAY_CLIP, Keys::PROPERTY_RETARGET_MAP, &retarget),
        (Keys::NODE_MIRROR, Keys::PROPERTY_MIRROR_MAP, &mirror),
        (Keys::NODE_MOTION_MATCH, Keys::PROPERTY_DATABASE, &database),
    ] {
        let node = created(&mut app, &thread, kind).id;
        let at = center(
            &app,
            entity,
            item(
                &app,
                entity,
                "graph-items",
                &property_key(node, property),
                "graph-property-asset",
            ),
        );
        click_at(&mut app, at);
        assert!(is_open(&app, entity), "{property}");
        for asset in all {
            assert_eq!(
                has_item(
                    &app,
                    entity,
                    "field-options",
                    &format!("value\n{asset}"),
                    "field-option"
                ),
                asset == offered,
                "{property} and {asset}"
            );
        }
        let option = center(
            &app,
            entity,
            item(
                &app,
                entity,
                "field-options",
                &format!("value\n{offered}"),
                "field-option",
            ),
        );
        click_at(&mut app, option);
        let held = held_value(&thread, node, property);
        assert!(
            matches!(&held, Some(GraphValue::Asset(asset)) if &asset.asset.to_string() == offered),
            "{held:?}"
        );
        // The next node takes this one's place on the canvas.
        thread
            .handle()
            .with_session(|session| {
                assert!(
                    session
                        .graphs_mut()
                        .delete_selected_graph_elements()
                        .0
                        .is_success()
                )
            })
            .unwrap();
        run_until_idle(&mut app);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
