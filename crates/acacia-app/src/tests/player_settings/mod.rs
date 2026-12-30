use super::*;

#[test]
fn default_values() {
    let config = PlayerSettings::default();
    assert_eq!(config.default_width, 1920);
    assert_eq!(config.default_height, 1080);
    assert_eq!(config.fullscreen_mode, WindowMode::Windowed);
    assert!(config.resizable);
    assert!(!config.transparent);
    assert!(config.decorations);
    assert!(!config.click_through);
    assert!(!config.fit_primary_monitor);
    assert!(!config.always_on_top);
    assert_eq!(config.present_mode, PresentMode::On);
    assert_eq!(config.target_frame_rate, -1);
    assert_eq!(config.frame_update_mode, FrameUpdateMode::Continuous);
    assert_eq!(config.frame_render_mode, FrameRenderMode::Continuous);
    assert!(config.run_in_background);
    assert_eq!(config.color_space, ColorSpace::Linear);
    assert!(config.default_cursor_visible);
    assert_eq!(config.default_cursor_lock_mode, CursorLockMode::None);
    assert_eq!(config.web_canvas_resize_policy, WebCanvasResizePolicy::Browser);
    assert_eq!(config.web_render_scale_mode, WebRenderScaleMode::DevicePixelRatio);
    assert_eq!(config.web_fixed_render_scale, 1.0);
    assert_eq!(config.web_max_render_scale, 2.0);
    assert_eq!(config.default_text_scale, 1.0);
    assert!(config.follow_system_text_scale);
    assert!(!config.default_reduced_motion);
    assert!(config.follow_system_reduced_motion);
}

#[test]
fn toml_round_trip() {
    let config = PlayerSettings::default();
    let serialized = toml::to_string(&config).unwrap();
    let deserialized: PlayerSettings = toml::from_str(&serialized).unwrap();
    assert_eq!(config, deserialized);
}

#[test]
fn settings_provider_key_and_name() {
    assert_eq!(PlayerSettings::KEY, "player");
    assert_eq!(PlayerSettings::DISPLAY_NAME, "Player");
}

#[test]
fn settings_provider_to_value_table() {
    let config = PlayerSettings::default();
    let table = config.to_value_table().unwrap();
    assert_eq!(table.get("default_width").unwrap().as_integer(), Some(1920));
    assert_eq!(table.get("default_height").unwrap().as_integer(), Some(1080));
    assert_eq!(table.get("present_mode").unwrap().as_str(), Some("on"));
    assert_eq!(table.get("fullscreen_mode").unwrap().as_str(), Some("windowed"));
    assert_eq!(table.get("web_canvas_resize_policy").unwrap().as_str(), Some("browser"));
    assert_eq!(
        table.get("web_render_scale_mode").unwrap().as_str(),
        Some("device_pixel_ratio")
    );
}

#[test]
fn settings_provider_from_value_table_full() {
    let config = PlayerSettings {
        default_width: 2560,
        default_height: 1440,
        fullscreen_mode: WindowMode::Exclusive,
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        present_mode: PresentMode::Mailbox,
        target_frame_rate: 60,
        frame_update_mode: FrameUpdateMode::OnDemand,
        frame_render_mode: FrameRenderMode::OnDemand,
        run_in_background: false,
        color_space: ColorSpace::Gamma,
        default_cursor_visible: false,
        default_cursor_lock_mode: CursorLockMode::Confined,
        web_canvas_resize_policy: WebCanvasResizePolicy::Project,
        web_render_scale_mode: WebRenderScaleMode::Capped,
        web_fixed_render_scale: 1.5,
        web_max_render_scale: 1.75,
        default_text_scale: 1.25,
        follow_system_text_scale: false,
        default_reduced_motion: true,
        follow_system_reduced_motion: false,
    };
    let table = config.to_value_table().unwrap();
    let restored = PlayerSettings::from_value_table(&table).unwrap();
    assert_eq!(config, restored);
}

#[test]
fn settings_provider_from_value_table_partial() {
    let mut table = Table::new();
    table.insert("default_width".to_string(), Value::Integer(800));
    table.insert("present_mode".to_string(), Value::String("adaptive".to_string()));

    let config = PlayerSettings::from_value_table(&table).unwrap();
    // Overridden values
    assert_eq!(config.default_width, 800);
    assert_eq!(config.present_mode, PresentMode::Adaptive);
    // Default values preserved
    assert_eq!(config.default_height, 1080);
    assert_eq!(config.fullscreen_mode, WindowMode::Windowed);
    assert!(config.resizable);
    assert_eq!(config.target_frame_rate, -1);
    assert_eq!(config.frame_update_mode, FrameUpdateMode::Continuous);
    assert_eq!(config.frame_render_mode, FrameRenderMode::Continuous);
    assert_eq!(config.web_canvas_resize_policy, WebCanvasResizePolicy::Browser);
}

#[test]
fn a_default_text_scale_that_is_no_positive_number_is_refused() {
    let scaled = |scale: f64| {
        let mut table = Table::new();
        table.insert("default_text_scale".to_string(), Value::Float(scale));
        PlayerSettings::from_value_table(&table)
    };
    for scale in [0.0, -1.0] {
        let error = scaled(scale).expect_err("the scale is refused");
        assert!(
            matches!(&error, SettingsError::InvalidValue { field, .. } if field == "default_text_scale"),
            "a default text scale of {scale}: {error:?}"
        );
    }
    for scale in [f64::INFINITY, f64::NAN] {
        assert!(scaled(scale).is_err(), "a default text scale of {scale} is no value");
    }
    let mut table = Table::new();
    table.insert("default_text_scale".to_string(), Value::Float(0.5));
    assert_eq!(
        PlayerSettings::from_value_table(&table).unwrap().default_text_scale,
        0.5
    );
}

#[test]
fn settings_provider_from_value_table_empty() {
    let table = Table::new();
    let config = PlayerSettings::from_value_table(&table).unwrap();
    assert_eq!(config, PlayerSettings::default());
}

/// A saved player file with no `present_mode` loads with the default mode,
/// and a `vsync` key in it, which no field reads, changes nothing.
#[test]
#[cfg(feature = "std")]
fn a_saved_player_file_without_a_present_mode_loads_the_default_mode() {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::SettingsScope::Player.file(dir.path(), None, "player").unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "vsync = false\ndefault_width = 1280\n").unwrap();
    let mut world = acacia_ecs::World::new();
    let mut registry = crate::SettingsRegistry::new();
    registry.register::<PlayerSettings>();
    world.insert_resource(registry);

    if let Err(report) =
        crate::load_authored_runtime_settings(&mut world, dir.path(), |_| true, crate::UnownedProjectSettings::Reject)
    {
        panic!("{}", report.summary());
    }

    let player = world.resource::<PlayerSettings>();
    assert_eq!(player.present_mode, PresentMode::On);
    assert_eq!(player.default_width, 1280);
}

#[test]
fn settings_provider_round_trip() {
    let config = PlayerSettings {
        default_width: 3840,
        default_height: 2160,
        fullscreen_mode: WindowMode::Borderless,
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        present_mode: PresentMode::Off,
        target_frame_rate: 144,
        frame_update_mode: FrameUpdateMode::OnDemand,
        frame_render_mode: FrameRenderMode::Continuous,
        run_in_background: false,
        color_space: ColorSpace::Gamma,
        default_cursor_visible: false,
        default_cursor_lock_mode: CursorLockMode::Locked,
        web_canvas_resize_policy: WebCanvasResizePolicy::Manual,
        web_render_scale_mode: WebRenderScaleMode::Fixed,
        web_fixed_render_scale: 2.0,
        web_max_render_scale: 3.0,
        default_text_scale: 2.0,
        follow_system_text_scale: true,
        default_reduced_motion: true,
        follow_system_reduced_motion: false,
    };
    let table = config.to_value_table().unwrap();
    let restored = PlayerSettings::from_value_table(&table).unwrap();
    assert_eq!(config, restored);
}

#[test]
fn settings_provider_has_no_companion() {
    assert!(!PlayerSettings::has_companion());
}

#[test]
fn enum_serde_lowercase() {
    let config = PlayerSettings {
        fullscreen_mode: WindowMode::Borderless,
        color_space: ColorSpace::Gamma,
        default_cursor_lock_mode: CursorLockMode::Locked,
        web_canvas_resize_policy: WebCanvasResizePolicy::Project,
        web_render_scale_mode: WebRenderScaleMode::DevicePixelRatio,
        frame_update_mode: FrameUpdateMode::OnDemand,
        frame_render_mode: FrameRenderMode::OnDemand,
        ..Default::default()
    };
    let serialized = toml::to_string(&config).unwrap();
    assert!(serialized.contains("\"borderless\""));
    assert!(serialized.contains("\"gamma\""));
    assert!(serialized.contains("\"locked\""));
    assert!(serialized.contains("\"project\""));
    assert!(serialized.contains("\"device_pixel_ratio\""));
    assert!(serialized.contains("\"on_demand\""));
}

#[test]
fn frame_modes_reject_unknown_ffi_values() {
    assert_eq!(FrameUpdateMode::from_u8(0), Some(FrameUpdateMode::Continuous));
    assert_eq!(FrameUpdateMode::from_u8(1), Some(FrameUpdateMode::OnDemand));
    assert_eq!(FrameUpdateMode::from_u8(2), None);
    assert_eq!(FrameRenderMode::from_u8(0), Some(FrameRenderMode::Continuous));
    assert_eq!(FrameRenderMode::from_u8(1), Some(FrameRenderMode::OnDemand));
    assert_eq!(FrameRenderMode::from_u8(2), None);
    for mode in [
        PresentMode::Off,
        PresentMode::On,
        PresentMode::Adaptive,
        PresentMode::Mailbox,
    ] {
        assert_eq!(PresentMode::from_u8(mode.as_u8()), Some(mode));
    }
    assert_eq!(
        [
            PresentMode::Off,
            PresentMode::On,
            PresentMode::Adaptive,
            PresentMode::Mailbox
        ]
        .map(PresentMode::as_u8),
        [0, 1, 2, 3]
    );
    assert_eq!(PresentMode::from_u8(4), None);
}

#[test]
fn applying_player_settings_updates_the_existing_frame_demand() {
    let mut world = acacia_ecs::World::new();
    let demand = FrameDemand::default();
    world.insert_resource(demand.clone());
    let config = PlayerSettings {
        frame_update_mode: FrameUpdateMode::OnDemand,
        frame_render_mode: FrameRenderMode::OnDemand,
        ..PlayerSettings::default()
    };

    let apply = config.prepare_apply(&world).unwrap();
    apply(&mut world);

    assert_eq!(demand.update_mode(), FrameUpdateMode::OnDemand);
    assert_eq!(demand.render_mode(), FrameRenderMode::OnDemand);
    assert_eq!(
        world.resource::<PlayerSettings>().frame_update_mode,
        FrameUpdateMode::OnDemand
    );
}
