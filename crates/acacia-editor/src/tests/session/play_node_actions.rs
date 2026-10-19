//! Inspector node actions during play: each part of a node an action changes
//! reaches the running game, the way a field edit's one part does.

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
};

use crate::play::LiveNodeEdit;

use super::play::{inspector, lamp_state, LifecycleBackend, LiveEdits};
use super::{EditorSession, InspectorNodeAction};

/// The Lamp world, with a Fan component the Inspector can attach.
fn lamp_and_fan_session() -> EditorSession {
    let mut state = lamp_state();
    let mut fan = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Fan").unwrap(),
        "Fan",
        "Fan",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    fan.fields.push(acacia_api_desc::field_descriptor!(
        "speed",
        "Speed",
        FieldType::F32
    ));
    let mut manifest = state.component_manifest().cloned().expect("lamp manifest");
    manifest.components.push(fan);
    state.set_component_manifest(manifest);
    EditorSession::from_state(state)
}

/// Play `session` on a backend that records the live edits it receives.
fn playing(mut session: EditorSession) -> (EditorSession, LiveEdits) {
    let live_edits = LiveEdits::default();
    session
        .install_play_backend(LifecycleBackend::recording(&live_edits))
        .unwrap();
    session.enter_play_mode().unwrap();
    (session, live_edits)
}

fn act(session: &mut EditorSession, action: InspectorNodeAction<'_>) {
    let target = inspector(session).target.stamp;
    let result = session.act_on_inspector_node(&target, action);
    assert!(result.is_success(), "{result:?}");
}

/// Adding, resetting and removing a component and renaming the node during
/// play each reach the running game as the part of the node they change.
#[test]
fn component_and_name_actions_during_play_reach_the_running_game() {
    let (mut session, live_edits) = playing(lamp_and_fan_session());

    act(&mut session, InspectorNodeAction::AttachComponent("Fan"));
    act(&mut session, InspectorNodeAction::ResetComponent("Light"));
    act(&mut session, InspectorNodeAction::RemoveComponent("Fan"));
    let target = inspector(&session).target.stamp;
    let renamed = session.rename_inspector_target(&target, "Lantern");
    assert!(renamed.is_success(), "{renamed:?}");

    let sent = |node: &str, edit| (node.to_string(), edit);
    assert_eq!(
        *live_edits.lock().unwrap(),
        [
            sent("Lamp", LiveNodeEdit::ComponentFields("Fan".to_string())),
            sent("Lamp", LiveNodeEdit::ComponentFields("Light".to_string())),
            sent("Lamp", LiveNodeEdit::ComponentRemoved("Fan".to_string())),
            sent("Lantern", LiveNodeEdit::Name),
        ]
    );
    session.exit_play_mode().unwrap();
}

/// Reverting a node instance's overrides during play reaches each member
/// the revert changed, not only the node the Inspector shows.
#[test]
fn reverting_an_instance_during_play_reaches_each_member_it_changed() {
    let state = crate::state::tests::instance_with_moved_child();
    let (mut session, live_edits) = playing(EditorSession::from_state(state));

    act(&mut session, InspectorNodeAction::RevertAll);

    assert_eq!(
        *live_edits.lock().unwrap(),
        [("NodeAssetChild".to_string(), LiveNodeEdit::Transform)]
    );
    session.exit_play_mode().unwrap();
}
