use super::*;

#[test]
fn attach_script_uses_full_manifest_name_and_serializes_world_key() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.set_script_behavior_manifest(
        vec![script_behavior("SampleProject.Scripts.PlayerController")],
        None,
    );
    state.select_node(&node_id);

    let short = state.attach_script_to_selected_node("PlayerController");
    assert!(matches!(
        short,
        Err(EditorStateError::MissingScriptBehavior(name)) if name == "PlayerController"
    ));

    state
        .attach_script_to_selected_node("SampleProject.Scripts.PlayerController")
        .unwrap();
    let node_file = state.to_node_file().unwrap();

    assert_eq!(node_file.nodes[0].scripts.len(), 1);
    assert!(
        node_file.nodes[0]
            .scripts
            .contains_key("SampleProject.Scripts.PlayerController")
    );
}

#[test]
fn attach_script_rejects_invalid_names() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.set_assets(vec![AssetEntry::new(
        "script-1",
        "PlayerController.cs",
        "acacia.asset.script",
        "assets/scripts/csharp/PlayerController.cs",
    )]);
    state.select_node(&node_id);

    for name in [
        "bad/name",
        "game:Spinner",
        "game:::Spinner",
        "game::",
        "game.Game::Spinner",
    ] {
        assert!(matches!(
            state.attach_script_to_selected_node(name),
            Err(EditorStateError::InvalidScriptName(_))
        ));
    }
}

#[test]
fn attach_script_rejects_missing_compiled_behavior() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    let result = state.attach_script_to_selected_node("PlayerController");

    assert!(matches!(
        result,
        Err(EditorStateError::MissingScriptBehavior(name)) if name == "PlayerController"
    ));
}

#[test]
fn attach_script_rejects_unavailable_behavior_discovery() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.set_script_behavior_manifest(
        Vec::new(),
        Some("compiled script manifest was not found".to_string()),
    );
    state.select_node(&node_id);

    let result = state.attach_script_to_selected_node("PlayerController");

    assert!(matches!(
        result,
        Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(reason))
            if reason.contains("compiled script manifest")
    ));
}

#[test]
fn attach_script_rejects_short_name_alias() {
    let (mut state, node_id) =
        world_with_script_behaviors(&["Game.PlayerController", "Tools.PlayerController"]);

    let result = state.attach_script_to_node(&node_id, "PlayerController");

    assert!(matches!(
        result,
        Err(EditorStateError::MissingScriptBehavior(name)) if name == "PlayerController"
    ));
}

#[test]
fn attach_rule_general_is_anywhere() {
    assert_eq!(
        behavior_with_dimension(ScriptDimension::General).attach_rule(),
        ScriptAttachRule::Anywhere
    );
}

#[test]
fn attach_rule_dimensional_requires_match() {
    assert_eq!(
        behavior_with_dimension(ScriptDimension::D2).attach_rule(),
        ScriptAttachRule::Requires2D
    );
    assert_eq!(
        behavior_with_dimension(ScriptDimension::D3).attach_rule(),
        ScriptAttachRule::Requires3D
    );
}

#[test]
fn script_dimension_wire_key_round_trips() {
    for dimension in [
        ScriptDimension::General,
        ScriptDimension::D2,
        ScriptDimension::D3,
    ] {
        assert_eq!(
            ScriptDimension::from_wire_key(dimension.as_wire_key()),
            Some(dimension)
        );
    }
    assert_eq!(ScriptDimension::from_wire_key("invalid"), None);
    assert_eq!(ScriptDimension::from_wire_key(""), None);
}

#[test]
fn native_and_managed_behaviors_share_one_sorted_attach_list() {
    // Rust (`crate::Type`) and C# (`Ns.Type`) names occupy disjoint spaces, so the
    // two halves simply join and sort: the attach list reads identically to the
    // inspector regardless of a script's language.
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);
    state.set_native_script_behaviors(vec![script_behavior("my_game::Spinner")]);

    assert_eq!(
        behavior_names(&state),
        vec!["Game.Mover", "my_game::Spinner"]
    );
}

#[test]
fn managed_manifest_install_keeps_native_behaviors() {
    // A C# build reports only C# behaviours. Installing its manifest must not take
    // the project's Rust scripts out of the attach list - they are a separate half
    // that only a native refresh replaces.
    let mut state = EditorState::default();
    state.set_native_script_behaviors(vec![script_behavior("my_game::Spinner")]);
    state.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);

    assert_eq!(
        behavior_names(&state),
        vec!["Game.Mover", "my_game::Spinner"]
    );
}

#[test]
fn native_behavior_install_keeps_managed_behaviors() {
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);
    state.set_native_script_behaviors(vec![script_behavior("my_game::Spinner")]);
    state.set_native_script_behaviors(vec![script_behavior("my_game::Rotator")]);

    assert_eq!(
        behavior_names(&state),
        vec!["Game.Mover", "my_game::Rotator"]
    );
}

#[test]
fn native_behavior_refresh_resolves_scripts_while_managed_discovery_is_unavailable() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.set_script_behavior_manifest(Vec::new(), Some("missing C# manifest".to_string()));
    state.set_native_script_behaviors(vec![script_behavior("my_game::Spinner")]);

    state
        .attach_script_to_node(&node_id, "my_game::Spinner")
        .unwrap();
    assert!(
        state.to_node_file().unwrap().nodes[0]
            .scripts
            .contains_key("my_game::Spinner")
    );
    assert!(state.snapshot().diagnostics.is_empty());
    assert!(matches!(
        state.attach_script_to_node(&node_id, "Game.Mover"),
        Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(_))
    ));

    state.set_native_script_behaviors(Vec::new());
    assert!(
        state.snapshot().diagnostics.iter().any(|diagnostic| {
            diagnostic.code == EditorDiagnosticCode::ScriptManifestUnavailable
        })
    );
}

#[test]
fn opening_another_project_drops_both_behavior_halves() {
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);
    state.set_native_script_behaviors(vec![script_behavior("my_game::Spinner")]);

    state.set_project("other", "/tmp/other", "ready");

    assert!(behavior_names(&state).is_empty());
}

/// The attach list as the inspector reads it.
fn behavior_names(state: &EditorState) -> Vec<String> {
    state
        .snapshot()
        .script_behaviors
        .into_iter()
        .map(|behavior| behavior.full_name)
        .collect()
}

#[test]
fn attach_script_to_node_writes_and_detach_removes() {
    let (mut state, node_id) = world_with_script_behaviors(&["Game.SampleBehaviour"]);

    state
        .attach_script_to_node(&node_id, "Game.SampleBehaviour")
        .unwrap();
    let node_file = state.to_node_file().unwrap();
    assert!(
        node_file.nodes[0]
            .scripts
            .contains_key("Game.SampleBehaviour")
    );

    state
        .detach_script_from_node(&node_id, "Game.SampleBehaviour")
        .unwrap();
    let node_file = state.to_node_file().unwrap();
    assert!(
        !node_file.nodes[0]
            .scripts
            .contains_key("Game.SampleBehaviour")
    );
}

/// A world whose `Game.Health` script requires the `Game.Motor` script and the
/// native AudioListener, both still absent from the node.
fn world_with_health_requirements() -> (EditorState, String) {
    let (mut state, node_id) = world_with_script_behaviors(&[]);
    state.set_component_manifest(audio_listener_manifest());
    let motor = script_behavior("Game.Motor");
    let mut health = script_behavior("Game.Health");
    health.descriptor.required = vec![
        acacia_api_desc::DescriptorRef::new(motor.descriptor.key.clone()),
        acacia_api_desc::DescriptorRef::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        ),
    ];
    state.set_script_behavior_manifest(vec![health, motor], None);
    (state, node_id)
}

#[test]
fn attach_script_adds_required_components_in_one_undo_step() {
    let (mut state, node_id) = world_with_health_requirements();

    state
        .attach_script_to_node(&node_id, "Game.Health")
        .unwrap();

    let node = &state.to_node_file().unwrap().nodes[0];
    assert!(node.scripts.contains_key("Game.Health"));
    assert!(node.scripts.contains_key("Game.Motor"));
    assert!(node.components.contains_key("AudioListener"));

    state.undo().expect("the attach is undoable");
    let node = &state.to_node_file().unwrap().nodes[0];
    assert!(node.scripts.is_empty(), "{:?}", node.scripts.keys());
    assert!(node.components.is_empty(), "{:?}", node.components.keys());
    assert!(state.undo().is_none(), "the attach took more than one step");

    state.redo().expect("the attach is redoable");
    let node = &state.to_node_file().unwrap().nodes[0];
    assert_eq!(node.scripts.len(), 2);
    assert!(node.components.contains_key("AudioListener"));
}

#[test]
fn removing_what_an_attached_script_requires_is_refused() {
    let (mut state, node_id) = world_with_health_requirements();
    state
        .attach_script_to_node(&node_id, "Game.Health")
        .unwrap();

    assert!(matches!(
        state.detach_script_from_node(&node_id, "Game.Motor"),
        Err(EditorStateError::RequiredByAttached { required, dependent })
            if required == "Game.Motor" && dependent == "Game.Health"
    ));
    assert!(matches!(
        state.remove_component_from_node(&node_id, "AudioListener"),
        Err(EditorStateError::RequiredByAttached { required, dependent })
            if required == "AudioListener" && dependent == "Game.Health"
    ));

    state
        .detach_script_from_node(&node_id, "Game.Health")
        .unwrap();
    state
        .detach_script_from_node(&node_id, "Game.Motor")
        .unwrap();
    state
        .remove_component_from_node(&node_id, "AudioListener")
        .unwrap();
    let node = &state.to_node_file().unwrap().nodes[0];
    assert!(node.scripts.is_empty() && node.components.is_empty());
}
