//! The stack of layers a pose graph ends in and the bone mask of a layer, authored
//! from the Animation panel and checked against the artifact the build imported.

use acacia_animation3d_editor::pose_preview::PoseMaskView;
use acacia_animation3d_editor::session::PoseMaskEditing;
use acacia_graph_editor::graph_authoring::GraphImportState;
use acacia_graph_editor::session::GraphEditing;

use super::preview::{
    advance, clip_node, import_two_clip_rig, joint_height, port, press_panel, view,
};
use super::*;

const PACKAGES: [&str; 3] = ["acacia-graph", "acacia-animation3d", "acacia-import-gltf"];

/// A float parameter of the graph, under the name it runs by.
fn parameter(app: &mut App, thread: &SessionThread, name: &str) -> VariableId {
    let name = name.to_string();
    let id = thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().create_graph_variable(Keys::TYPE_FLOAT);
            assert!(result.is_success(), "{}", result.message);
            let graph = session.graphs().graph_snapshot().unwrap();
            let id = graph.document.variables.last().unwrap().id;
            let (result, _) = session
                .graphs_mut()
                .rename_graph_variable(&id.to_string(), &name);
            assert!(result.is_success(), "{}", result.message);
            id
        })
        .unwrap();
    run_until_idle(app);
    id
}

/// Pick the parameter that scales a selected node, on its card.
fn choose_alpha(app: &mut App, entity: acacia_core::Entity, node: NodeId, alpha: VariableId) {
    let row = property_key(node, Keys::PROPERTY_ALPHA_PARAM);
    let at = center(
        app,
        entity,
        item(app, entity, "graph-items", &row, "graph-property-enum"),
    );
    click_at(app, at);
    let at = center(
        app,
        entity,
        item(
            app,
            entity,
            "graph-enum-popup",
            &alpha.to_string(),
            "graph-enum-option",
        ),
    );
    click_at(app, at);
}

fn output(thread: &SessionThread) -> GraphNode {
    document(thread)
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
        .unwrap()
        .clone()
}

/// Replace the template's wire to the output with these.
fn rewire(app: &mut App, thread: &SessionThread, wires: Vec<(String, String)>) {
    let old = document(thread).edges[0].id.to_string();
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().disconnect_graph_edge(&old);
            assert!(result.is_success(), "{}", result.message);
            for (from, to) in &wires {
                let (result, _) = session.graphs_mut().connect_graph_ports(from, to);
                assert!(result.is_success(), "{}", result.message);
            }
        })
        .unwrap();
    run_until_idle(app);
}

fn import_state(thread: &SessionThread) -> GraphImportState {
    thread
        .handle()
        .with_session(|session| session.graphs().graph_snapshot().unwrap().import_state)
        .unwrap()
}

/// The node feeding an input of `node`.
fn feeding(thread: &SessionThread, node: &GraphNode, input: &str) -> Option<NodeId> {
    let input = port(node, input);
    document(thread)
        .edges
        .iter()
        .find(|edge| edge.to.port.is_some_and(|port| port.to_string() == input))
        .map(|edge| edge.from.node)
}

fn press_row(
    app: &mut App,
    entity: acacia_core::Entity,
    collection: &str,
    row: impl ToString,
    button: &str,
) {
    let at = center(
        app,
        entity,
        item(app, entity, collection, &row.to_string(), button),
    );
    click_at(app, at);
}

fn commit_row(
    app: &mut App,
    entity: acacia_core::Entity,
    collection: &str,
    row: &str,
    field: &str,
    text: &str,
) {
    let at = center(app, entity, item(app, entity, collection, row, field));
    commit_text(app, at, text);
}

fn stack_order(app: &App, entity: acacia_core::Entity) -> Vec<String> {
    rows(app, entity, "pose-layers")
        .iter()
        .map(|row| match &row.key {
            acacia_ui_mount::UiSelectionKey::Text(key) => key.to_string(),
            key => panic!("{key:?}"),
        })
        .collect()
}

fn mask_view(thread: &SessionThread) -> Option<PoseMaskView> {
    thread
        .handle()
        .read()
        .snapshot
        .extensions
        .get::<PoseMaskView>()
        .cloned()
}

fn mask_list(thread: &SessionThread, node: NodeId) -> Vec<f64> {
    match held_value(thread, node, Keys::PROPERTY_MASK_WEIGHTS) {
        Some(GraphValue::List(list)) => list
            .values
            .iter()
            .map(|value| match value {
                GraphValue::F64(weight) => *weight,
                held => panic!("{held:?}"),
            })
            .collect(),
        None => Vec::new(),
        held => panic!("{held:?}"),
    }
}

/// The stack reads the output's chain, and a move rewires it as one edit: the
/// output takes the layer it swapped up, and each source stays with its layer.
#[test]
fn a_stack_lists_its_layers_and_moves_them_as_one_edit() {
    let (temp, mut app, thread, entity, _source) = fixture_packages(&PACKAGES);
    let (near, far) = import_two_clip_rig(&temp, &thread);
    let mix = parameter(&mut app, &thread, "mix");
    let add = parameter(&mut app, &thread, "add");
    let near = clip_node(&thread, near, 0.0);
    let far = clip_node(&thread, far, 200.0);
    let additive = created(&mut app, &thread, Keys::NODE_ADDITIVE_BLEND);
    let layer = created(&mut app, &thread, Keys::NODE_LAYER_BLEND);
    // The two cards share a point, so these are set as the card's field sets them.
    // Picking one on the card is the next test's.
    let picks = [(additive.id, add), (layer.id, mix)]
        .map(|(node, alpha)| (node.to_string(), alpha.to_string()));
    thread
        .handle()
        .with_session(move |session| {
            for (node, alpha) in &picks {
                let (result, _) = session.graphs_mut().set_graph_node_property_by_text(
                    node,
                    Keys::PROPERTY_ALPHA_PARAM,
                    alpha,
                );
                assert!(result.is_success(), "{}", result.message);
            }
        })
        .unwrap();
    run_until_idle(&mut app);
    let end = output(&thread);
    rewire(
        &mut app,
        &thread,
        vec![
            (
                port(&near, Keys::PORT_PLAY_CLIP_POSE),
                port(&layer, Keys::PORT_LAYER_BLEND_BASE),
            ),
            (
                port(&far, Keys::PORT_PLAY_CLIP_POSE),
                port(&layer, Keys::PORT_LAYER_BLEND_OVERLAY),
            ),
            (
                port(&layer, Keys::PORT_LAYER_BLEND_POSE),
                port(&additive, Keys::PORT_ADDITIVE_BLEND_BASE),
            ),
            (
                port(&far, Keys::PORT_PLAY_CLIP_POSE),
                port(&additive, Keys::PORT_ADDITIVE_BLEND_ADDITIVE),
            ),
            (
                port(&additive, Keys::PORT_ADDITIVE_BLEND_POSE),
                port(&end, Keys::PORT_OUTPUT_INPUT),
            ),
        ],
    );
    assert_eq!(import_state(&thread), GraphImportState::Imported);
    show(&mut app, "assets", "animation");

    let (additive_row, layer_row, near_row) = (
        additive.id.to_string(),
        layer.id.to_string(),
        near.id.to_string(),
    );
    let original = [additive_row.clone(), layer_row.clone(), near_row.clone()];
    let moved = [layer_row.clone(), additive_row.clone(), near_row.clone()];
    assert_eq!(stack_order(&app, entity), original);
    let label = |app: &App, row: &str| row_text(app, entity, "pose-layers", row, "label");
    assert_eq!(
        label(&app, &additive_row),
        "Additive Blend: adds Play Clip against the rest pose, by add"
    );
    assert_eq!(
        label(&app, &layer_row),
        "Layer Blend: Play Clip, by mix, no mask"
    );
    assert_eq!(label(&app, &near_row), "Play Clip: the base pose");

    let wired_as = |thread: &SessionThread, top: NodeId, middle_base: NodeId, last_base: NodeId| {
        assert_eq!(feeding(thread, &end, Keys::PORT_OUTPUT_INPUT), Some(top));
        let (middle, last) = if top == layer.id {
            (&layer, &additive)
        } else {
            (&additive, &layer)
        };
        let base = |node: &GraphNode| {
            if node.id == layer.id {
                Keys::PORT_LAYER_BLEND_BASE
            } else {
                Keys::PORT_ADDITIVE_BLEND_BASE
            }
        };
        assert_eq!(feeding(thread, middle, base(middle)), Some(middle_base));
        assert_eq!(feeding(thread, last, base(last)), Some(last_base));
        assert_eq!(
            feeding(thread, &layer, Keys::PORT_LAYER_BLEND_OVERLAY),
            Some(far.id)
        );
        assert_eq!(
            feeding(thread, &additive, Keys::PORT_ADDITIVE_BLEND_ADDITIVE),
            Some(far.id)
        );
    };
    wired_as(&thread, additive.id, layer.id, near.id);

    press_row(
        &mut app,
        entity,
        "pose-layers",
        &additive_row,
        "pose-layer-down",
    );
    assert_eq!(stack_order(&app, entity), moved);
    wired_as(&thread, layer.id, additive.id, near.id);
    assert_eq!(import_state(&thread), GraphImportState::Imported);

    // Nothing goes beneath the base, whichever way it is asked.
    press_row(
        &mut app,
        entity,
        "pose-layers",
        &additive_row,
        "pose-layer-down",
    );
    assert_eq!(stack_order(&app, entity), moved);
    let refused = additive_row.clone();
    let refused = thread
        .handle()
        .with_session(move |session| session.move_pose_layer(&refused, false))
        .unwrap();
    assert!(!refused.is_success());

    press_row(
        &mut app,
        entity,
        "pose-layers",
        &additive_row,
        "pose-layer-up",
    );
    assert_eq!(stack_order(&app, entity), original);
    wired_as(&thread, additive.id, layer.id, near.id);

    // Each move is one step to undo.
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(stack_order(&app, entity), moved);
    wired_as(&thread, layer.id, additive.id, near.id);
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(stack_order(&app, entity), original);
    wired_as(&thread, additive.id, layer.id, near.id);

    // The row reads the document, so an edit the card makes shows here.
    let renamed = mix.to_string();
    thread
        .handle()
        .with_session(move |session| {
            session
                .graphs_mut()
                .rename_graph_variable(&renamed, "Mix")
                .0
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        label(&app, &layer_row),
        "Layer Blend: Play Clip, by Mix, no mask"
    );

    press_row(
        &mut app,
        entity,
        "pose-layers",
        &layer_row,
        "pose-layer-reveal",
    );
    let selected = thread
        .handle()
        .with_session(|session| session.graphs().graph_snapshot().unwrap().view.primary)
        .unwrap();
    assert_eq!(selected, Some(GraphElementId::Node(layer.id)));

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A mask written from the panel reaches the bones of the running preview, whose
/// parameters stay what they were set to through each rebuild.
#[test]
fn a_mask_written_from_the_panel_reaches_the_running_preview() {
    let (temp, mut app, thread, entity, _source) = fixture_packages(&PACKAGES);
    let (near, far) = import_two_clip_rig(&temp, &thread);
    let mix = parameter(&mut app, &thread, "mix");
    let near = clip_node(&thread, near, 0.0);
    let far = clip_node(&thread, far, 200.0);
    let layer = created(&mut app, &thread, Keys::NODE_LAYER_BLEND);
    choose_alpha(&mut app, entity, layer.id, mix);
    let end = output(&thread);
    rewire(
        &mut app,
        &thread,
        vec![
            (
                port(&near, Keys::PORT_PLAY_CLIP_POSE),
                port(&layer, Keys::PORT_LAYER_BLEND_BASE),
            ),
            (
                port(&far, Keys::PORT_PLAY_CLIP_POSE),
                port(&layer, Keys::PORT_LAYER_BLEND_OVERLAY),
            ),
            (
                port(&layer, Keys::PORT_LAYER_BLEND_POSE),
                port(&end, Keys::PORT_OUTPUT_INPUT),
            ),
        ],
    );
    assert_eq!(import_state(&thread), GraphImportState::Imported);
    show(&mut app, "assets", "animation");
    press_panel(&mut app, entity, "pose-preview-open");
    assert!(view(&thread).frame.is_some(), "{}", view(&thread).status);

    // The parameter's row drives the graph as its owner would at runtime.
    let reaches = |app: &mut App, thread: &SessionThread, near: bool| {
        advance(app, thread, 0.25);
        let height = joint_height(thread);
        let span = if near { 1.0..=2.0 } else { 5.0..=6.0 };
        assert!(span.contains(&height), "expected {span:?}, at {height}");
    };
    let set_mix = |app: &mut App, value: &str| {
        commit_row(
            app,
            entity,
            "pose-preview-parameters",
            "mix",
            "pose-preview-parameter",
            value,
        );
    };
    reaches(&mut app, &thread, true);
    assert_eq!(
        row_text(&app, entity, "pose-preview-parameters", "mix", "label"),
        "mix (float)"
    );
    set_mix(&mut app, "1");
    reaches(&mut app, &thread, false);
    set_mix(&mut app, "0");
    reaches(&mut app, &thread, true);
    set_mix(&mut app, "not a number");
    let field = item(
        &app,
        entity,
        "pose-preview-parameters",
        "mix",
        "pose-preview-parameter",
    );
    assert_eq!(
        text_of(&app, entity, field),
        "0",
        "what a parameter cannot take leaves it as it was"
    );
    let at = center(&app, entity, field);
    type_at(&mut app, at, "0.5");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(
        text_of(&app, entity, field),
        "0",
        "Escape asks for the row back"
    );
    set_mix(&mut app, "1");
    reaches(&mut app, &thread, false);

    // Opening reads the skeleton, and writes nothing until a weight is asked for.
    press_row(&mut app, entity, "pose-layers", layer.id, "pose-layer-mask");
    let opened = mask_view(&thread).unwrap();
    assert_eq!(opened.title, "Layer Blend");
    assert_eq!(opened.bones.len(), 2);
    assert_eq!(
        row_text(&app, entity, "pose-mask-bones", "1", "label"),
        "\u{a0}\u{a0}joint"
    );
    assert_eq!(
        row_text(&app, entity, "pose-mask-bones", "1", "weight"),
        "1"
    );
    assert_eq!(
        text_of(&app, entity, element(&app, entity, "pose-mask-status")),
        "No mask: every bone takes this layer whole."
    );
    assert!(mask_list(&thread, layer.id).is_empty());
    let bottom = |app: &App, id: &str| {
        let [_, y, _, height] = rect(app, entity, element(app, entity, id));
        y + height
    };
    let shortest = bottom(&app, "animation-panel");
    assert!(
        bottom(&app, "pose-preview-panel") <= shortest + 0.5,
        "the panel scrolls within its parent rather than past it"
    );
    assert!(
        bottom(&app, "animation-new") <= shortest + 0.5,
        "the parent's toolbar stays reachable with the mask open"
    );

    press_row(&mut app, entity, "pose-mask-bones", "1", "pose-mask-bone");
    assert!(mask_view(&thread).unwrap().bones[1].selected);
    assert_eq!(
        row_text(&app, entity, "pose-mask-bones", "1", "class"),
        "selected"
    );

    // One weight fills the list out to every bone, or the others would keep no
    // pose. The joint goes back to the base with the parameter still at 1.
    let weight = |app: &mut App, row: &str, value: &str| {
        commit_row(
            app,
            entity,
            "pose-mask-bones",
            row,
            "pose-mask-weight",
            value,
        );
    };
    weight(&mut app, "1", "0");
    assert_eq!(mask_list(&thread, layer.id), [1.0, 0.0]);
    assert_eq!(import_state(&thread), GraphImportState::Imported);
    reaches(&mut app, &thread, true);
    assert_eq!(
        row_text(&app, entity, "pose-preview-parameters", "mix", "value"),
        "1"
    );
    assert!(mask_view(&thread).unwrap().bones[1].selected);

    // A weight outside 0 to 1 is refused and the list stays.
    weight(&mut app, "1", "2");
    assert_eq!(mask_list(&thread, layer.id), [1.0, 0.0]);
    let field = item(&app, entity, "pose-mask-bones", "1", "pose-mask-weight");
    assert_eq!(text_of(&app, entity, field), "0");

    press_panel(&mut app, entity, "pose-mask-none");
    assert_eq!(mask_list(&thread, layer.id), [0.0, 0.0]);
    press_panel(&mut app, entity, "pose-mask-all");
    assert_eq!(mask_list(&thread, layer.id), [1.0, 1.0]);
    reaches(&mut app, &thread, false);
    press_panel(&mut app, entity, "pose-mask-none");
    weight(&mut app, "0", "1");
    assert_eq!(mask_list(&thread, layer.id), [1.0, 0.0]);
    reaches(&mut app, &thread, true);

    // Below a bone goes down the hierarchy, as one edit.
    press_row(&mut app, entity, "pose-mask-bones", "0", "pose-mask-spread");
    assert_eq!(mask_list(&thread, layer.id), [1.0, 1.0]);
    reaches(&mut app, &thread, false);
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(mask_list(&thread, layer.id), [1.0, 0.0]);
    reaches(&mut app, &thread, true);

    // Removing takes the property away, and the row says what the mask holds.
    press_panel(&mut app, entity, "pose-mask-remove");
    assert!(mask_list(&thread, layer.id).is_empty());
    reaches(&mut app, &thread, false);
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(mask_list(&thread, layer.id), [1.0, 0.0]);

    press_panel(&mut app, entity, "pose-mask-close");
    assert_eq!(mask_view(&thread), None);
    assert_eq!(
        row_text(&app, entity, "pose-layers", &layer.id.to_string(), "label"),
        "Layer Blend: Play Clip, by mix, 2 mask weights"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Without a skeleton there are no bones to weigh, and the panel says so.
#[test]
fn a_mask_without_a_skeleton_says_what_it_needs() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let layer = created(&mut app, &thread, Keys::NODE_LAYER_BLEND);
    let end = output(&thread);
    rewire(
        &mut app,
        &thread,
        vec![(
            port(&layer, Keys::PORT_LAYER_BLEND_POSE),
            port(&end, Keys::PORT_OUTPUT_INPUT),
        )],
    );
    show(&mut app, "assets", "animation");
    press_row(&mut app, entity, "pose-layers", layer.id, "pose-layer-mask");
    assert_eq!(
        text_of(&app, entity, element(&app, entity, "pose-mask-status")),
        "Set this graph's skeleton to edit a mask."
    );
    assert!(mask_view(&thread).unwrap().bones.is_empty());
    press_panel(&mut app, entity, "pose-mask-none");
    assert!(mask_list(&thread, layer.id).is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
