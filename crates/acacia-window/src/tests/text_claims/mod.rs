use super::*;
use crate::{PRIMARY_WINDOW_ID, WindowCommand};

const CHAT: Rect = Rect {
    x: 8.0,
    y: 70.0,
    width: 2.0,
    height: 20.0,
};
const CARET: Rect = Rect {
    x: 40.0,
    y: 10.0,
    width: 1.0,
    height: 18.0,
};

fn at(area: Rect) -> Option<TextInputClaim> {
    Some(TextInputClaim {
        candidate_area: Some(area),
        ..Default::default()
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
    assert_eq!(world.resource::<WindowState>().ime_candidate_area, Some(CHAT));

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
            WindowCommand::SetImeCandidateArea { id: window, area: None },
        ],
        "the platform hears only what changed, once"
    );
    assert_eq!(world.resource::<TextInputClaims>().resolve(window), (false, None));
}

#[test]
fn text_input_purpose_follows_highest_active_owner_and_emits_window_command() {
    let mut world = World::new();
    world.insert_resource(WindowState::default());
    world.insert_resource(WindowCommands::default());
    let window = PRIMARY_WINDOW_ID;

    claim_text_input(
        &mut world,
        window,
        TextInputOwner::Game,
        Some(TextInputClaim {
            candidate_area: Some(CHAT),
            purpose: TextInputPurpose::Search,
        }),
    );
    assert_eq!(
        world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Search
    );

    // UI outranks Game and changes IME purpose to Email.
    claim_text_input(
        &mut world,
        window,
        TextInputOwner::Ui,
        Some(TextInputClaim {
            candidate_area: Some(CARET),
            purpose: TextInputPurpose::Email,
        }),
    );
    assert_eq!(
        world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Email
    );

    // Releasing UI yields purpose cleanly back to Game's Search claim.
    claim_text_input(&mut world, window, TextInputOwner::Ui, None);
    assert_eq!(
        world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Search
    );

    // Releasing the last owner resets purpose back to default Text.
    claim_text_input(&mut world, window, TextInputOwner::Game, None);
    assert_eq!(
        world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Text
    );

    let purpose_cmds: Vec<TextInputPurpose> = world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter_map(|cmd| match cmd {
            WindowCommand::SetTextInputPurpose { purpose, .. } => Some(*purpose),
            _ => None,
        })
        .collect();
    assert_eq!(
        purpose_cmds,
        [
            TextInputPurpose::Search,
            TextInputPurpose::Email,
            TextInputPurpose::Search,
            TextInputPurpose::Text,
        ]
    );
}
