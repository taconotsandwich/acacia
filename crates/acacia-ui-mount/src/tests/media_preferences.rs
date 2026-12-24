use acacia_app::PlayerSettings;
use acacia_ecs::World;
use acacia_window::SystemPreferences;

use super::{UIMediaPreferences, UIMediaPreferencesError, ui_media_preferences_system};
use crate::engine::{MediaPreference, UIMediaPreferencesState};

/// A world holding `preferences`, the reader's `system` settings and, when
/// given, the project's `player` settings, after one sync.
fn synced(preferences: UIMediaPreferences, system: SystemPreferences, player: Option<PlayerSettings>) -> World {
    let mut world = World::new();
    world.insert_resource(preferences);
    world.insert_resource(system);
    if let Some(player) = player {
        world.insert_resource(player);
    }
    ui_media_preferences_system(&mut world);
    world
}

fn preferences(world: &World) -> UIMediaPreferences {
    *world.resource::<UIMediaPreferences>()
}

#[test]
fn text_starts_at_its_initial_size_and_motion_as_authored() {
    let preferences = UIMediaPreferences::default();

    assert_eq!(preferences.text_scale(), 1.0);
    assert!(!preferences.reduced_motion());
    let state = UIMediaPreferencesState::of(&preferences);
    assert!(state.text_scale.follow_system && state.reduced_motion.follow_system);
}

#[test]
fn a_preference_is_what_a_script_set_else_the_followed_system_setting_else_the_default() {
    let mut preference = MediaPreference::following_system(1.0);
    assert_eq!(preference.value(), 1.0, "the default stands alone");

    preference.system = Some(1.5);
    assert_eq!(
        preference.value(),
        1.5,
        "the system setting the project follows wins over the default"
    );

    preference.follow_system = false;
    assert_eq!(
        preference.value(),
        1.0,
        "a system setting the project does not follow decides nothing"
    );

    preference.follow_system = true;
    preference.chosen = Some(2.0);
    assert_eq!(preference.value(), 2.0, "what a script set wins over both");
}

#[test]
fn a_script_sets_and_resets_the_text_scale() {
    let mut preferences = UIMediaPreferences::default();
    UIMediaPreferencesState::of_mut(&mut preferences).text_scale.system = Some(1.25);

    preferences.set_text_scale(2.0).unwrap();
    assert_eq!(preferences.text_scale(), 2.0);

    preferences.reset_text_scale();
    assert_eq!(preferences.text_scale(), 1.25, "the system setting decides again");
}

#[test]
fn a_text_scale_that_is_no_finite_number_above_zero_is_refused() {
    let mut preferences = UIMediaPreferences::default();
    preferences.set_text_scale(1.5).unwrap();

    for scale in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert_eq!(
            preferences.set_text_scale(scale),
            Err(UIMediaPreferencesError::TextScaleOutOfRange),
            "a text scale of {scale}"
        );
    }
    assert_eq!(preferences.text_scale(), 1.5, "a refused scale changes nothing");
    preferences.set_text_scale(0.01).unwrap();
    assert_eq!(preferences.text_scale(), 0.01);
}

#[test]
fn a_script_sets_and_resets_reduced_motion() {
    let mut preferences = UIMediaPreferences::default();
    UIMediaPreferencesState::of_mut(&mut preferences).reduced_motion.system = Some(true);
    assert!(preferences.reduced_motion());

    preferences.set_reduced_motion(false);
    assert!(
        !preferences.reduced_motion(),
        "what a script set wins over the system setting"
    );

    preferences.reset_reduced_motion();
    assert!(preferences.reduced_motion());
}

#[test]
fn the_sync_brings_in_the_system_settings_and_the_projects_defaults() {
    let player = PlayerSettings {
        default_text_scale: 1.25,
        follow_system_text_scale: false,
        default_reduced_motion: true,
        follow_system_reduced_motion: false,
        ..PlayerSettings::default()
    };
    let system = SystemPreferences {
        text_scale: Some(2.0),
        reduced_motion: Some(false),
    };

    let world = synced(UIMediaPreferences::default(), system, Some(player));

    let state = *UIMediaPreferencesState::of(&preferences(&world));
    assert_eq!(state.text_scale.system, Some(2.0));
    assert_eq!(state.reduced_motion.system, Some(false));
    assert_eq!(
        (state.text_scale.default, state.text_scale.follow_system),
        (1.25, false)
    );
    assert_eq!(
        (state.reduced_motion.default, state.reduced_motion.follow_system),
        (true, false)
    );
    assert_eq!(preferences(&world).text_scale(), 1.25);
    assert!(preferences(&world).reduced_motion());
}

#[test]
fn the_sync_follows_the_system_where_the_project_does() {
    let system = SystemPreferences {
        text_scale: Some(1.5),
        reduced_motion: Some(true),
    };

    let world = synced(UIMediaPreferences::default(), system, Some(PlayerSettings::default()));

    assert_eq!(preferences(&world).text_scale(), 1.5);
    assert!(preferences(&world).reduced_motion());
}

#[test]
fn the_sync_keeps_what_a_script_set() {
    let mut chosen = UIMediaPreferences::default();
    chosen.set_text_scale(3.0).unwrap();
    chosen.set_reduced_motion(false);
    let system = SystemPreferences {
        text_scale: Some(1.5),
        reduced_motion: Some(true),
    };

    let world = synced(chosen, system, Some(PlayerSettings::default()));

    assert_eq!(preferences(&world).text_scale(), 3.0);
    assert!(!preferences(&world).reduced_motion());
}

#[test]
fn a_text_scale_that_is_no_finite_number_above_zero_is_unreported_or_the_initial_size() {
    for scale in [0.0, -2.0, f32::INFINITY, f32::NAN] {
        let player = PlayerSettings {
            default_text_scale: scale,
            ..PlayerSettings::default()
        };
        let system = SystemPreferences {
            text_scale: Some(scale),
            reduced_motion: None,
        };

        let world = synced(UIMediaPreferences::default(), system, Some(player));

        let state = *UIMediaPreferencesState::of(&preferences(&world));
        assert_eq!(state.text_scale.system, None, "a system text scale of {scale}");
        assert_eq!(state.text_scale.default, 1.0, "a project text scale of {scale}");
    }
}

#[test]
fn without_player_settings_the_defaults_stay() {
    let mut preferences_before = UIMediaPreferences::default();
    let state = UIMediaPreferencesState::of_mut(&mut preferences_before);
    state.text_scale.default = 1.75;
    state.reduced_motion.follow_system = false;

    let world = synced(preferences_before, SystemPreferences::default(), None);

    let state = *UIMediaPreferencesState::of(&preferences(&world));
    assert_eq!(state.text_scale.default, 1.75);
    assert!(!state.reduced_motion.follow_system);
}

#[test]
fn the_sync_reads_no_system_setting_where_the_backend_reported_none() {
    let mut world = World::new();
    let mut before = UIMediaPreferences::default();
    UIMediaPreferencesState::of_mut(&mut before).text_scale.system = Some(2.0);
    world.insert_resource(before);

    ui_media_preferences_system(&mut world);

    assert_eq!(
        UIMediaPreferencesState::of(&preferences(&world)).text_scale.system,
        None
    );
    assert_eq!(preferences(&world).text_scale(), 1.0);
}

#[test]
fn the_sync_does_nothing_without_the_preferences() {
    let mut world = World::new();
    world.insert_resource(SystemPreferences {
        text_scale: Some(2.0),
        reduced_motion: Some(true),
    });

    ui_media_preferences_system(&mut world);

    assert!(world.get_resource::<UIMediaPreferences>().is_none());
}
