use super::*;
use crate::{WindowCommand, PRIMARY_WINDOW_ID};

const CHAT: WindowCandidateArea = WindowCandidateArea {
    x: 8.0,
    y: 70.0,
    width: 2.0,
    height: 20.0,
};
const CARET: WindowCandidateArea = WindowCandidateArea {
    x: 40.0,
    y: 10.0,
    width: 1.0,
    height: 18.0,
};

fn at(area: WindowCandidateArea) -> Option<TextInputClaim> {
    Some(TextInputClaim {
        candidate_area: Some(area),
    })
}

#[test]
fn text_input_stays_on_until_the_last_owner_releases_it() {
    let mut world = World::new();
    world.insert_resource(WindowState::default());
    world.insert_resource(WindowCommands::default());
    let window = PRIMARY_WINDOW_ID;

    claim_text_input(&mut world, window, TextInputOwner::Game, at(CHAT));
    claim_text_input(&mut world, window, TextInputOwner::Ui, at(CARET));
    assert_eq!(
        world.resource::<WindowState>().ime_candidate_area,
        Some(CARET),
        "a focused field composes at its own caret"
    );

    claim_text_input(&mut world, window, TextInputOwner::Ui, None);
    assert!(
        world.resource::<WindowState>().text_input_enabled,
        "the game still holds text input once the field lets go"
    );
    assert_eq!(
        world.resource::<WindowState>().ime_candidate_area,
        Some(CHAT)
    );

    claim_text_input(&mut world, window, TextInputOwner::Game, None);
    claim_text_input(&mut world, window, TextInputOwner::Game, None);
    assert!(!world.resource::<WindowState>().text_input_enabled);
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [
            WindowCommand::SetTextInputEnabled {
                id: window,
                enabled: true
            },
            WindowCommand::SetImeCandidateArea {
                id: window,
                area: Some(CHAT)
            },
            WindowCommand::SetImeCandidateArea {
                id: window,
                area: Some(CARET)
            },
            WindowCommand::SetImeCandidateArea {
                id: window,
                area: Some(CHAT)
            },
            WindowCommand::SetTextInputEnabled {
                id: window,
                enabled: false
            },
            WindowCommand::SetImeCandidateArea {
                id: window,
                area: None
            },
        ],
        "the platform hears only what changed, once"
    );
    assert_eq!(
        world.resource::<TextInputClaims>().resolve(window),
        (false, None)
    );
}
