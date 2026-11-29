use super::*;

#[test]
fn a_node_made_with_the_palette_lands_in_the_region_the_view_stands_in() {
    let mut fixture = fixture(None);
    let machine = fixture.nodes.machine;
    let held = fixture.nodes.held;
    fixture.enter(machine);
    let before = fixture.graph().nodes.len();
    let blank = fixture.node_point(held);
    fixture.double_click([blank[0], blank[1] + 180.0]);
    viewport::keys(&mut fixture.app, &[("Enter", true), ("Enter", false)]);
    let graph = fixture.graph();
    assert_eq!(graph.nodes.len(), before + 1);
    let made = graph.nodes.last().unwrap();
    assert_eq!(made.parent, Some(machine));
    assert!(
        fixture
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut fixture.app);
    assert_eq!(fixture.graph().nodes.len(), before);
    assert_eq!(fixture.region(), [machine]);
    finish(fixture);
}

#[test]
fn a_drag_reorders_ordered_children_in_one_undo_step() {
    let mut fixture = fixture(None);
    let sequence = fixture.nodes.sequence;
    let [first, second, third] = fixture.nodes.steps;
    fixture.enter(sequence);
    let order = |fixture: &HierarchyFixture| {
        let graph = fixture.graph();
        let children = graph.children(Some(sequence));
        children.iter().map(|child| child.id).collect::<Vec<_>>()
    };
    assert_eq!(order(&fixture), [first, second, third]);

    let start = fixture.node_point(third);
    fixture.drag(start, [start[0], start[1] - 150.0]);
    assert_eq!(order(&fixture), [first, third, second]);
    let title = |fixture: &HierarchyFixture, node: NodeId| {
        let row = item(
            &fixture.app,
            fixture.entity,
            "graph-items",
            &format!("node:{node}"),
            "graph-node-title",
        );
        let store = fixture.app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(fixture.entity).unwrap(), row)
            .unwrap()
            .to_string()
    };
    assert!(title(&fixture, third).starts_with("2. "));
    let saved = GraphSourceDocument::parse(&std::fs::read(&fixture.source).unwrap())
        .unwrap()
        .into_graph();
    assert_eq!(saved, fixture.graph());

    assert!(
        fixture
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut fixture.app);
    assert_eq!(order(&fixture), [first, second, third]);
    finish(fixture);
}

#[test]
fn a_node_moves_into_a_container_by_a_drop_and_out_by_its_menu() {
    let mut fixture = fixture(None);
    let (machine, inner, held) = (
        fixture.nodes.machine,
        fixture.nodes.inner,
        fixture.nodes.held,
    );
    fixture.enter(machine);
    let parent = |fixture: &HierarchyFixture| fixture.graph().node(held).unwrap().parent;
    assert_eq!(parent(&fixture), Some(machine));

    let start = fixture.node_point(held);
    let end = fixture.node_point(inner);
    fixture.drag(start, end);
    assert_eq!(parent(&fixture), Some(inner));
    assert_eq!(fixture.region(), [machine]);

    fixture.enter(inner);
    let point = fixture.node_point(held);
    context_menus::open_context(&mut fixture.app, point);
    context_menus::context_command(&mut fixture.app, fixture.entity, "move-out");
    assert_eq!(parent(&fixture), Some(machine));
    finish(fixture);
}
