use super::*;

#[test]
fn minimal_plugins_insert_variable_time_without_fixed_step() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    assert!(app.world.get_resource::<AppExit>().is_some());
    assert!(app.world.get_resource::<Time>().is_some());
    assert!(app.world.get_resource::<FixedTimestep>().is_none());
}

#[test]
fn default_plugins_share_the_canonical_fixed_simulation_clock() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);

    assert!(app.world.get_resource::<FixedTimestep>().is_some());
}

#[test]
#[cfg(feature = "std")]
fn default_plugins_feed_host_time_into_the_fixed_accumulator() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    crate::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_before_schedule(core::time::Duration::from_millis(25));

    app.update_guarded().unwrap();

    assert_eq!(app.world.resource::<FixedTimestep>().delta_secs, 0.025);
}

#[test]
fn minimal_plugins_register_player_settings() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let registry = app.world.resource::<SettingsRegistry>();
    assert!(
        registry.get(PlayerSettings::KEY).is_some(),
        "player settings provider should be registered"
    );
}

/// Only the test runner reads the testing settings, so a player never
/// registers them.
#[cfg(feature = "std")]
#[test]
fn minimal_plugins_leave_the_testing_settings_to_authoring_tools() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    assert!(
        app.world
            .resource::<SettingsRegistry>()
            .get(TestingSettings::KEY)
            .is_none()
    );
    assert!(app.world.get_resource::<TestingSettings>().is_none());
}

#[test]
fn server_plugins_share_the_canonical_fixed_simulation_clock() {
    let mut app = App::new();
    app.add_plugins(ServerPlugins);

    assert!(app.world.get_resource::<FixedTimestep>().is_some());
}

#[test]
#[cfg(feature = "std")]
fn minimal_plugins_load_player_settings_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Player.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        crate::settings::bake_settings_fixture(
            "default_width = 2560\ndefault_height = 1440\npresent_mode = \"mailbox\"\nframe_update_mode = \"on_demand\"\nframe_render_mode = \"on_demand\"\n",
        ),
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    load_all_settings(&mut app.world, dir.path(), UnownedProjectSettings::Reject);

    let config = app.world.resource::<PlayerSettings>();
    assert_eq!(config.default_width, 2560);
    assert_eq!(config.default_height, 1440);
    assert_eq!(config.present_mode, crate::PresentMode::Mailbox);
    let demand = app.world.resource::<FrameDemand>();
    assert_eq!(demand.update_mode(), FrameUpdateMode::OnDemand);
    assert_eq!(demand.render_mode(), FrameRenderMode::OnDemand);
    // Fields absent from the file keep their defaults.
    assert!(config.resizable);
}

#[test]
#[cfg(feature = "std")]
fn player_settings_are_not_loaded_from_project_scope() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        crate::settings::bake_settings_fixture("default_width = 2560\n"),
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    load_all_settings(&mut app.world, dir.path(), UnownedProjectSettings::Reject);

    assert_eq!(
        app.world.resource::<PlayerSettings>().default_width,
        PlayerSettings::default().default_width
    );
}

#[test]
#[cfg(feature = "std")]
fn minimal_plugins_advance_time_once_per_update() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    app.update();
    assert_eq!(app.world.resource::<Time>().frame_count(), 1);

    crate::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.25);
    app.update();
    let time = app.world.resource::<Time>();
    assert_eq!(time.frame_count(), 2);
    assert_eq!(time.delta_time(), 0.25);
}
