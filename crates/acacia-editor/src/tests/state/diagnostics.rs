use super::*;

#[test]
fn inspector_sections_group_by_component_and_track_fold() {
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    attach_world_document(&mut state);
    let node = typed_component_node(&Uuid::from_u128(0x1).to_string());
    let node_id = node.id.clone();
    state.set_nodes(vec![node]);
    state.select_node(&node_id);

    let sections = state.snapshot().inspector_sections;
    // Node + Transform + the TypedSample component.
    assert!(sections.iter().any(|s| s.kind == SectionKind::Intrinsic));
    assert!(sections.iter().any(|s| s.kind == SectionKind::Transform));
    let component = sections
        .iter()
        .find(|s| s.kind == SectionKind::Component)
        .expect("component section");
    assert!(component.is_removable);
    assert!(!component.collapsed);
    let fold_key = component.fold_key.clone();

    // Folding is sticky and survives a re-snapshot.
    state.toggle_section_fold(&fold_key);
    let folded = state.snapshot().inspector_sections;
    assert!(
        folded
            .iter()
            .find(|s| s.fold_key == fold_key)
            .unwrap()
            .collapsed
    );

    // Transform / Node sections are never removable.
    assert!(
        folded
            .iter()
            .filter(|s| matches!(s.kind, SectionKind::Intrinsic | SectionKind::Transform))
            .all(|s| !s.is_removable)
    );

    // Expand-all clears the fold state.
    state.set_all_sections_folded(false);
    assert!(
        state
            .snapshot()
            .inspector_sections
            .iter()
            .all(|s| !s.collapsed)
    );
}

#[test]
fn raw_component_sections_keep_component_identity() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let id = Uuid::from_u128(0x1).to_string();
    let mut node = Node::new(id.clone(), "Sprite");
    let mut sprite = acacia_binary::Table::new();
    sprite.insert("Visible".to_string(), acacia_binary::Value::Boolean(true));
    sprite.insert("SortLayer".to_string(), acacia_binary::Value::Integer(1));
    node.components.insert(
        "SpriteRenderer".to_string(),
        acacia_binary::Value::Table(sprite),
    );
    state.set_nodes(vec![node]);
    state.select_node(&id);

    let snapshot = state.snapshot();
    let component = snapshot
        .inspector_sections
        .iter()
        .find(|section| section.fold_key == "SpriteRenderer")
        .expect("raw component section");
    assert_eq!(component.kind, SectionKind::Component);
    assert_eq!(component.title, "SpriteRenderer");
    assert_eq!(component.component, "SpriteRenderer");
    assert!(component.is_removable);
    assert!(
        component
            .fields
            .iter()
            .all(|field| field.component == "SpriteRenderer")
    );
}

#[test]
fn diagnostics_skip_components_until_manifest_is_loaded() {
    let mut state = EditorState::default();
    let id = Uuid::from_u128(0x1).to_string();
    let mut node = Node::new(id.clone(), "Sprite");
    node.components.insert(
        "SpriteRenderer".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);

    let unloaded = state.snapshot();
    assert!(!unloaded.component_manifest_available);
    assert!(unloaded.diagnostics.is_empty());

    state.set_component_manifest(DescriptorManifest::new());
    let loaded = state.snapshot();
    assert!(loaded.component_manifest_available);
    assert_eq!(loaded.diagnostics.len(), 1);
    assert_eq!(
        loaded.diagnostics[0].code,
        EditorDiagnosticCode::MissingComponentDescriptor
    );
    assert_eq!(loaded.diagnostics[0].node_id(), Some(id.as_str()));
    assert_eq!(loaded.diagnostics[0].subject, "SpriteRenderer");
}

#[test]
fn diagnostics_match_stable_component_identities_and_ignore_disabled_marker() {
    let mut state = EditorState::default();
    let manifest = audio_listener_manifest();
    let descriptor = manifest.components[0].clone();
    let descriptor_id = descriptor.id.to_string();
    let mut node = Node::new("node", "Audio");
    for component in [
        descriptor.name.as_str(),
        descriptor.key.as_str(),
        descriptor_id.as_str(),
    ] {
        node.components.insert(
            component.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    node.components.insert(
        DISABLED_COMPONENT_KEY.to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node.clone()]);

    assert!(state.snapshot().diagnostics.is_empty());

    node.components.insert(
        descriptor.display_name.clone(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let diagnostics = state.snapshot().diagnostics;
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].code,
        EditorDiagnosticCode::MissingComponentDescriptor
    );
    assert_eq!(diagnostics[0].subject, descriptor.display_name);
}

#[test]
fn diagnostics_match_scripts_by_full_name_only() {
    let mut state = EditorState::default();
    let mut valid = Node::new("valid", "Valid");
    valid.scripts.insert(
        "Game.PlayerController".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut simple = Node::new("simple", "Simple");
    simple.scripts.insert(
        "PlayerController".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![valid, simple]);
    state.set_script_behavior_manifest(vec![script_behavior("Game.PlayerController")], None);

    let diagnostics = state.snapshot().diagnostics;
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].code,
        EditorDiagnosticCode::MissingScriptBehavior
    );
    assert_eq!(diagnostics[0].node_id(), Some("simple"));
    assert_eq!(diagnostics[0].subject, "PlayerController");
}

#[test]
fn diagnostics_report_script_manifest_unavailable_once() {
    let mut state = EditorState::default();
    let mut a = Node::new("a", "A");
    a.scripts.insert(
        "Game.A".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut b = Node::new("b", "B");
    b.scripts.insert(
        "Game.B".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![a, b]);
    state.set_script_behavior_manifest(Vec::new(), Some("missing manifest".to_string()));

    let snapshot = state.snapshot();
    assert_eq!(snapshot.console_entries.len(), 0);
    assert_eq!(snapshot.diagnostics.len(), 1);
    assert_eq!(
        snapshot.diagnostics[0].code,
        EditorDiagnosticCode::ScriptManifestUnavailable
    );
    assert_eq!(snapshot.diagnostics[0].node_id(), None);
    let console_entries = console_entries_with_diagnostics(&snapshot);
    assert_eq!(console_entries.len(), 1);
    assert_eq!(console_entries[0].source, "validation");
}

#[test]
fn diagnostics_are_deterministic_and_do_not_mutate_console_history() {
    let mut state = EditorState::default();
    state.set_component_manifest(DescriptorManifest::new());
    let mut node = Node::new("node", "Node");
    node.components.insert(
        "Zed".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    node.components.insert(
        "Alpha".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    node.scripts.insert(
        "Game.Zed".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    node.scripts.insert(
        "Game.Alpha".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);

    let snapshot = state.snapshot();
    assert_eq!(
        snapshot
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.subject.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "Zed", "Game.Alpha", "Game.Zed"]
    );
    assert_eq!(snapshot.console_entries.len(), 0);
    assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 4);
    assert_eq!(state.snapshot().console_entries.len(), 0);
}

#[test]
fn non_instance_nodes_never_report_overrides() {
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    attach_world_document(&mut state);
    let node = typed_component_node(&Uuid::from_u128(0x1).to_string());
    let node_id = node.id.clone();
    state.set_nodes(vec![node]);
    state.select_node(&node_id);

    let snapshot = state.snapshot();
    assert!(
        snapshot
            .inspector_fields
            .iter()
            .all(|field| !field.is_overridden && field.revert_value.is_none()),
        "a plain (non-instance) node has no overrides"
    );
}
