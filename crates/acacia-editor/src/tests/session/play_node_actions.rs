//! Inspector node actions during play: each part of a node an action changes
//! reaches the running game, the way a field edit's one part does.

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
};

use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

use crate::host::{EditorHost, object};
use crate::play::LiveNodeEdit;

use super::play::{LifecycleBackend, LiveEdits, inspector, lamp_state};
use super::{EditorSession, InspectorNodeAction};

/// The Lamp world, with a Fan component and a Spin script the Inspector
/// can attach.
pub(super) fn lamp_and_fan_session() -> EditorSession {
    EditorSession::from_state(lamp_and_fan_state())
}

pub(super) fn lamp_and_fan_state() -> crate::state::EditorState {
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
    let mut spin = crate::state::ScriptBehaviorEntry::managed(
        "Game.Spin",
        "Spin",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    spin.descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "speed",
            "Speed",
            FieldType::F32
        ));
    state.set_script_behavior_manifest(vec![spin], None);
    state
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

fn route(session: &mut EditorSession, api: &str, arguments: Vec<(&str, EditorHostValue)>) {
    let node = session.snapshot().nodes[0].id.clone();
    let request = arguments.into_iter().fold(
        EditorHostRequest::new(format!("Acacia.Editor.Inspection.Inspector.{api}"))
            .with_argument("node", node.into()),
        |request, (name, value)| request.with_argument(name, value),
    );
    let response = EditorHost::new().dispatch(session, request);
    assert!(response.is_success(), "{api}: {response:?}");
}

#[test]
fn world_inspector_component_field_route_during_play_reaches_the_running_game() {
    let session = lamp_and_fan_session();
    let (mut session, live_edits) = playing(session);
    let node = session.snapshot().nodes[0].id.clone();
    let host = EditorHost::new();
    let component = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", node.into())
            .with_argument("component", "Light".into())
            .with_argument("field", "weight".into())
            .with_argument("value", "3.0".into()),
    );
    assert!(component.is_success(), "component field: {component:?}");
    assert_eq!(
        *live_edits.lock().unwrap(),
        [(
            "Lamp".to_string(),
            LiveNodeEdit::ComponentFields("Light".to_string())
        )]
    );
    session.exit_play_mode().unwrap();
}

#[test]
fn world_inspector_script_field_route_during_play_reaches_the_running_game() {
    let mut session = lamp_and_fan_session();
    route(
        &mut session,
        "AttachScript",
        vec![("script", "Game.Spin".into())],
    );
    let (mut session, live_edits) = playing(session);
    let node = session.snapshot().nodes[0].id.clone();
    let response = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.World.WorldInspector.SetScriptField")
            .with_argument("node", node.into())
            .with_argument("scriptName", "Game.Spin".into())
            .with_argument("field", "speed".into())
            .with_argument("value", "2.5".into()),
    );
    assert!(response.is_success(), "script field: {response:?}");
    assert_eq!(
        *live_edits.lock().unwrap(),
        [("Lamp".to_string(), LiveNodeEdit::Scripts)]
    );
    session.exit_play_mode().unwrap();
}

/// What a script or a tool changes through the host's Inspector routes
/// during play reaches the running game as the part of the node it changes,
/// the way the same change made in the Inspector does.
#[test]
fn host_inspector_routes_during_play_reach_the_running_game() {
    let (mut session, live_edits) = playing(lamp_and_fan_session());

    route(
        &mut session,
        "AttachComponent",
        vec![("componentType", "Fan".into())],
    );
    route(
        &mut session,
        "SetValue",
        vec![
            ("componentType", "Fan".into()),
            ("path", "speed".into()),
            (
                "value",
                object([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(3.0)),
                ]),
            ),
        ],
    );
    route(
        &mut session,
        "ResetComponent",
        vec![("componentType", "Light".into())],
    );
    route(
        &mut session,
        "SetSectionEnabled",
        vec![
            ("section", "Light".into()),
            ("enabled", EditorHostValue::Bool(false)),
        ],
    );
    route(
        &mut session,
        "RemoveComponent",
        vec![("componentType", "Fan".into())],
    );
    route(
        &mut session,
        "AttachScript",
        vec![("script", "Game.Spin".into())],
    );
    route(
        &mut session,
        "DetachScript",
        vec![("script", "Game.Spin".into())],
    );

    let sent = |edit| ("Lamp".to_string(), edit);
    assert_eq!(
        *live_edits.lock().unwrap(),
        [
            sent(LiveNodeEdit::ComponentFields("Fan".to_string())),
            sent(LiveNodeEdit::ComponentFields("Fan".to_string())),
            sent(LiveNodeEdit::ComponentFields("Light".to_string())),
            sent(LiveNodeEdit::ComponentEnabled("Light".to_string())),
            sent(LiveNodeEdit::ComponentRemoved("Fan".to_string())),
            sent(LiveNodeEdit::Scripts),
            sent(LiveNodeEdit::Scripts),
        ]
    );
    session.exit_play_mode().unwrap();
}
