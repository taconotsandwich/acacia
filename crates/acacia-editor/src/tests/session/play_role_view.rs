use acacia_api_desc::RoleScope;

use super::super::play::lamp_state;
use super::super::role_view::{in_role, outside_rows};
use super::*;
use crate::presentation::role_view::RoleView;

#[test]
fn a_running_world_is_viewed_as_it_was_loaded_and_the_role_comes_back() {
    let mut state = lamp_state();
    let lamp = std::sync::Arc::unwrap_or_clone(state.snapshot().nodes.remove(0));
    state.set_nodes(vec![in_role(lamp, "server")]);
    let mut session = EditorSession::from_state(state);
    session.presentation_mut().hierarchy.role = RoleScope::Client;
    let authored = outside_rows(&session);
    assert_eq!(authored.len(), 1);
    session.role_view.clear();

    let (mut session, _game) = playing_with(session);
    assert_eq!(outside_rows(&session), []);
    assert!(session.snapshot().outside_role.is_none());
    assert_eq!(
        format!("{:?}", session.role_view),
        format!("{:?}", RoleView::default()),
        "a running world is not asked"
    );
    assert_eq!(session.snapshot().presentation.hierarchy.role, RoleScope::Client);

    session.exit_play_mode().unwrap();
    assert_eq!(outside_rows(&session), authored);
}
