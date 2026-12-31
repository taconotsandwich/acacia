use super::*;
use crate::test_support::editor_events::Recorder;
use acacia_editor::state::{EditorState, Node};
use acacia_editor_protocol::events::EditorEventKind;

fn parsed_events(raw: Vec<String>) -> Vec<serde_json::Value> {
    raw.into_iter()
        .map(|event| serde_json::from_str(&event).expect("valid event json"))
        .collect()
}

fn find_event<'a>(events: &'a [serde_json::Value], kind: &str) -> Option<&'a serde_json::Value> {
    events.iter().find(|event| event["kind"] == kind)
}

fn project_session() -> (tempfile::TempDir, Rc<RefCell<EditorSession>>) {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(project.join("assets/worlds")).unwrap();
    let mut state = EditorState::default();
    state.set_project("EventsTest", project.display().to_string(), "Ready");
    let session = Rc::new(RefCell::new(EditorSession::from_state(state)));
    (dir, session)
}

#[test]
fn world_changed_payload_covers_open_reload_revert_save_as_unsaved_and_close() {
    let (_dir, session) = project_session();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    // Open a fresh world at path A from no open world.
    assert!(
        session
            .borrow_mut()
            .new_world(Some("assets/worlds/a.acacia".into()))
            .is_success()
    );
    assert!(session.borrow_mut().save_world().is_success());
    let a_nodes: Vec<String> = session
        .borrow()
        .with_hierarchy_nodes(|nodes| nodes.iter().map(|node| node.id.clone()).collect());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let world = find_event(&heard, "worldChanged").expect("worldChanged on new world");
    assert!(
        world.get("path").is_none(),
        "legacy path field must be removed: {world}"
    );
    assert_eq!(world["previousPath"], serde_json::Value::Null);
    assert_eq!(world["currentPath"], "assets/worlds/a.acacia");
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on new world");
    assert_eq!(hierarchy["added"], serde_json::json!(a_nodes));
    assert_eq!(hierarchy["removed"], serde_json::json!([]));
    assert_eq!(hierarchy["modified"], serde_json::json!([]));

    // Reload / revert the same world A from disk: previousPath == currentPath,
    // and every node appears in both removed and added with modified empty.
    assert!(session.borrow_mut().open_world("assets/worlds/a.acacia").is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let world = find_event(&heard, "worldChanged").expect("worldChanged on reload/revert");
    assert_eq!(world["previousPath"], "assets/worlds/a.acacia");
    assert_eq!(world["currentPath"], "assets/worlds/a.acacia");
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on reload/revert");
    assert_eq!(hierarchy["removed"], serde_json::json!(a_nodes));
    assert_eq!(hierarchy["added"], serde_json::json!(a_nodes));
    assert_eq!(hierarchy["modified"], serde_json::json!([]));

    // Save As A -> B: WorldChanged reports previous -> current without replacing hierarchy.
    assert!(
        session
            .borrow_mut()
            .save_world_as("assets/worlds/b.acacia")
            .is_success()
    );
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let world = find_event(&heard, "worldChanged").expect("worldChanged on Save As");
    assert_eq!(world["previousPath"], "assets/worlds/a.acacia");
    assert_eq!(world["currentPath"], "assets/worlds/b.acacia");
    assert!(
        find_event(&heard, "hierarchyChanged").is_none(),
        "Save As must not emit HierarchyChanged when nodes did not change: {heard:?}"
    );

    // Unsaved new world reports the exact path WorldDocument answers.
    assert!(session.borrow_mut().new_world(None).is_success());
    let expected_unsaved = session.borrow().world_document_path().map(str::to_owned);
    assert_eq!(expected_unsaved.as_deref(), Some("assets/worlds/untitled.acacia"));
    let untitled_nodes: Vec<String> = session
        .borrow()
        .with_hierarchy_nodes(|nodes| nodes.iter().map(|node| node.id.clone()).collect());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let world = find_event(&heard, "worldChanged").expect("worldChanged on unsaved world");
    assert_eq!(world["previousPath"], "assets/worlds/b.acacia");
    assert_eq!(world["currentPath"], serde_json::json!(expected_unsaved));

    // Closing the world reports previousPath -> null and puts old nodes in removed.
    assert!(session.borrow_mut().close_world_document().is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let world = find_event(&heard, "worldChanged").expect("worldChanged on close");
    assert_eq!(world["previousPath"], "assets/worlds/untitled.acacia");
    assert_eq!(world["currentPath"], serde_json::Value::Null);
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on close");
    assert_eq!(hierarchy["added"], serde_json::json!([]));
    assert_eq!(hierarchy["removed"], serde_json::json!(untitled_nodes));
    assert_eq!(hierarchy["modified"], serde_json::json!([]));
}

#[test]
fn hierarchy_changed_payload_tracks_structure_and_excludes_component_edits() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    // Create two sibling nodes under the world root.
    let root = session.borrow().with_hierarchy_nodes(|nodes| nodes[0].id.clone());
    assert!(session.borrow_mut().create_node().is_success());
    let first = session.borrow().selected_node_ids()[0].clone();
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on create");
    assert_eq!(hierarchy["added"], serde_json::json!([first]));
    assert_eq!(hierarchy["removed"], serde_json::json!([]));
    assert_eq!(hierarchy["modified"], serde_json::json!([]));

    assert!(session.borrow_mut().create_node().is_success());
    let second = session.borrow().selected_node_ids()[0].clone();
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on second create");
    assert_eq!(hierarchy["added"], serde_json::json!([second]));
    assert_eq!(hierarchy["removed"], serde_json::json!([]));

    // Reparent both nodes under `root` so they are ordered siblings (`first` at 0, `second` at 1).
    assert!(session.borrow_mut().reparent_node(&first, Some(&root)).is_success());
    events.deliver(&session);
    code.take();
    assert!(session.borrow_mut().reparent_node(&second, Some(&root)).is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on reparent");
    assert_eq!(hierarchy["modified"], serde_json::json!([second]));

    // Component/transform edit on `first` + rename on `second` in one tick:
    // only `second` appears in modified (component edits are excluded).
    assert!(
        session
            .borrow_mut()
            .set_node_transform(&first, [4.0, 5.0, 6.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3])
            .is_success()
    );
    assert!(session.borrow_mut().rename_node(&second, "RenamedSecond").is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on rename");
    assert_eq!(hierarchy["added"], serde_json::json!([]));
    assert_eq!(hierarchy["removed"], serde_json::json!([]));
    assert_eq!(hierarchy["modified"], serde_json::json!([second]));

    // Toggling active flag puts the node in modified.
    assert!(session.borrow_mut().set_node_active(&first, false).is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on active toggle");
    assert_eq!(hierarchy["modified"], serde_json::json!([first]));

    // Reordering siblings includes every sibling whose order changed.
    assert!(session.borrow_mut().reorder_node(&second, 0).is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on reorder");
    let modified = hierarchy["modified"].as_array().expect("modified array");
    assert!(
        modified.contains(&serde_json::json!(second)) && modified.contains(&serde_json::json!(first)),
        "sibling reorder must include both moved node and shifted sibling: {hierarchy}"
    );

    // Deleting a node puts it in removed.
    assert!(session.borrow_mut().delete_nodes(&[second.as_str()]).is_success());
    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on delete");
    assert_eq!(hierarchy["added"], serde_json::json!([]));
    assert_eq!(hierarchy["removed"], serde_json::json!([second]));
}

#[test]
fn hierarchy_changed_diff_handles_ten_thousand_nodes_via_map() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.new_world("assets/worlds/large.acacia");
    let root_id = state.expanded_nodes()[0].id.clone();
    let mut nodes = Vec::with_capacity(10_000);
    nodes.push((*state.expanded_nodes()[0]).clone());
    for index in 1..10_000 {
        let mut node = Node::new(format!("node-{index:05}"), format!("Item {index}"));
        node.parent_id = Some(root_id.clone());
        node.order = index;
        nodes.push(node);
    }
    state.set_nodes(nodes);
    let session = Rc::new(RefCell::new(EditorSession::from_state(state)));
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    assert!(
        session
            .borrow_mut()
            .rename_node("node-05000", "Renamed Mid")
            .is_success()
    );
    assert!(session.borrow_mut().delete_nodes(&["node-09999"]).is_success());
    assert!(session.borrow_mut().create_node().is_success());
    let created = session.borrow().selected_node_ids()[0].clone();

    events.deliver(&session);
    let heard = parsed_events(code.take());
    let hierarchy = find_event(&heard, "hierarchyChanged").expect("hierarchyChanged on 10k world");
    assert_eq!(hierarchy["added"], serde_json::json!([created]));
    assert_eq!(hierarchy["removed"], serde_json::json!(["node-09999"]));
    assert_eq!(hierarchy["modified"], serde_json::json!(["node-05000"]));
}

#[test]
fn unsubscribed_payload_events_skip_payload_construction_while_refreshing_menus() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    // Subscribe to nothing; authoring edits must still refresh menus and
    // return true from deliver(), without building hierarchy diffs or raising.
    code.unsubscribe_all();
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    let reads_before = code.menu_reads.get();

    assert!(session.borrow_mut().create_node().is_success());
    let node = session.borrow().selected_node_ids()[0].clone();
    assert!(
        events.deliver(&session),
        "authoring edits must still return true to refresh managed surfaces"
    );
    assert_eq!(
        code.menu_reads.get(),
        reads_before + 1,
        "menu validators must still re-read when authoring state changes"
    );
    assert!(code.take().is_empty(), "unsubscribed code must receive no events");
    assert_eq!(
        events.hierarchy_diff_count(),
        0,
        "hierarchy diff must not run when nobody subscribes to HierarchyChanged"
    );

    // Once a subscriber attaches to HierarchyChanged, the diff runs and raises.
    code.subscribe(EditorEventKind::HierarchyChanged);
    assert!(session.borrow_mut().rename_node(&node, "Observed").is_success());
    assert!(events.deliver(&session));
    assert_eq!(events.hierarchy_diff_count(), 1);
    let heard = parsed_events(code.take());
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0]["kind"], "hierarchyChanged");
    assert_eq!(heard[0]["modified"], serde_json::json!([node]));
}

#[test]
fn undo_changed_payload_uses_observed_state_not_post_handler_mutations() {
    struct MutatingOnSelection {
        session: Rc<RefCell<EditorSession>>,
        mutated: Cell<bool>,
        undo_events: RefCell<Vec<serde_json::Value>>,
    }

    impl EditorCode for MutatingOnSelection {
        fn run_hooks(&self, _hook: PlayModeHook) -> Result<(), EditorCodeError> {
            Ok(())
        }

        fn has_subscribers(&self, kind: EditorEventKind) -> bool {
            matches!(kind, EditorEventKind::SelectionChanged | EditorEventKind::UndoChanged)
        }

        fn raise(&self, event: &EditorEvent) -> Result<(), EditorCodeError> {
            match event {
                EditorEvent::SelectionChanged { .. } if !self.mutated.replace(true) => {
                    // Mutate undo history from an earlier handler in the SAME delivery.
                    assert!(self.session.borrow_mut().undo().is_success());
                }
                EditorEvent::UndoChanged { .. } => {
                    self.undo_events
                        .borrow_mut()
                        .push(serde_json::from_str(&event.to_json()).unwrap());
                }
                _ => {}
            }
            Ok(())
        }

        fn disabled_commands(&self) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }

        fn run_build_processors(&self, _stage: &BuildStage) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }

        fn run_asset_postprocessors(&self, _changes: &ImportedAssetChanges) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }
    }

    let session = editor();
    let events = EditorEvents::default();
    let code = Rc::new(MutatingOnSelection {
        session: Rc::clone(&session),
        mutated: Cell::new(false),
        undo_events: RefCell::new(Vec::new()),
    });
    events.connect(code.clone(), &session.borrow());

    assert!(session.borrow_mut().create_node().is_success());
    events.deliver(&session);

    // First delivery's UndoChanged MUST reflect the create_node state BEFORE
    // SelectionChanged called undo()!
    let first_delivery = std::mem::take(&mut *code.undo_events.borrow_mut());
    assert_eq!(first_delivery.len(), 1, "{first_delivery:?}");
    assert_eq!(
        first_delivery[0],
        serde_json::json!({
            "kind": "undoChanged",
            "canUndo": true,
            "canRedo": false,
            "nextUndoLabel": "Create node Node",
            "nextRedoLabel": null,
        })
    );

    // Second delivery reports the undo() performed by SelectionChanged.
    events.deliver(&session);
    let second_delivery = std::mem::take(&mut *code.undo_events.borrow_mut());
    assert_eq!(second_delivery.len(), 1, "{second_delivery:?}");
    assert_eq!(
        second_delivery[0],
        serde_json::json!({
            "kind": "undoChanged",
            "canUndo": false,
            "canRedo": true,
            "nextUndoLabel": null,
            "nextRedoLabel": "Create node Node",
        })
    );

    // Redo reports restored canUndo + label.
    assert!(session.borrow_mut().redo().is_success());
    events.deliver(&session);
    let third_delivery = std::mem::take(&mut *code.undo_events.borrow_mut());
    assert_eq!(third_delivery.len(), 1, "{third_delivery:?}");
    assert_eq!(
        third_delivery[0],
        serde_json::json!({
            "kind": "undoChanged",
            "canUndo": true,
            "canRedo": false,
            "nextUndoLabel": "Create node Node",
            "nextRedoLabel": null,
        })
    );
}
