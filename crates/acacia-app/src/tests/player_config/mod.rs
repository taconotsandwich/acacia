use super::*;

#[test]
fn default_values() {
    let config = PlayerConfig::default();
    assert_eq!(config.default_width, 1920);
    assert_eq!(config.default_height, 1080);
    assert_eq!(config.fullscreen_mode, FullscreenMode::Windowed);
    assert!(config.resizable);
    assert!(!config.transparent);
    assert!(config.decorations);
    assert!(!config.click_through);
    assert!(!config.fit_primary_monitor);
    assert!(!config.always_on_top);
    assert!(config.vsync);
    assert_eq!(config.target_frame_rate, -1);
    assert_eq!(config.frame_update_mode, FrameUpdateMode::Continuous);
    assert_eq!(config.frame_render_mode, FrameRenderMode::Continuous);
    assert!(config.run_in_background);
    assert_eq!(config.color_space, ColorSpace::Linear);
    assert!(config.default_cursor_visible);
    assert_eq!(config.default_cursor_lock_mode, CursorLockMode::None);
    assert_eq!(
        config.web_canvas_resize_policy,
        WebCanvasResizePolicy::Browser
    );
    assert_eq!(
        config.web_render_scale_mode,
        WebRenderScaleMode::DevicePixelRatio
    );
    assert_eq!(config.web_fixed_render_scale, 1.0);
    assert_eq!(config.web_max_render_scale, 2.0);
}

#[test]
fn toml_round_trip() {
    let config = PlayerConfig::default();
    let serialized = toml::to_string(&config).unwrap();
    let deserialized: PlayerConfig = toml::from_str(&serialized).unwrap();
    assert_eq!(config, deserialized);
}

#[test]
fn settings_provider_key_and_name() {
    assert_eq!(PlayerConfig::KEY, "player");
    assert_eq!(PlayerConfig::DISPLAY_NAME, "Player");
}

#[test]
fn settings_provider_to_value_table() {
    let config = PlayerConfig::default();
    let table = config.to_value_table().unwrap();
    assert_eq!(table.get("default_width").unwrap().as_integer(), Some(1920));
    assert_eq!(
        table.get("default_height").unwrap().as_integer(),
        Some(1080)
    );
    assert_eq!(table.get("vsync").unwrap().as_bool(), Some(true));
    assert_eq!(
        table.get("fullscreen_mode").unwrap().as_str(),
        Some("windowed")
    );
    assert_eq!(
        table.get("web_canvas_resize_policy").unwrap().as_str(),
        Some("browser")
    );
    assert_eq!(
        table.get("web_render_scale_mode").unwrap().as_str(),
        Some("device_pixel_ratio")
    );
}

#[test]
fn settings_provider_from_value_table_full() {
    let config = PlayerConfig {
        default_width: 2560,
        default_height: 1440,
        fullscreen_mode: FullscreenMode::Exclusive,
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        vsync: false,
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
    };
    let table = config.to_value_table().unwrap();
    let restored = PlayerConfig::from_value_table(&table).unwrap();
    assert_eq!(config, restored);
}

#[test]
fn settings_provider_from_value_table_partial() {
    let mut table = Table::new();
    table.insert("default_width".to_string(), Value::Integer(800));
    table.insert("vsync".to_string(), Value::Boolean(false));

    let config = PlayerConfig::from_value_table(&table).unwrap();
    // Overridden values
    assert_eq!(config.default_width, 800);
    assert!(!config.vsync);
    // Default values preserved
    assert_eq!(config.default_height, 1080);
    assert_eq!(config.fullscreen_mode, FullscreenMode::Windowed);
    assert!(config.resizable);
    assert_eq!(config.target_frame_rate, -1);
    assert_eq!(config.frame_update_mode, FrameUpdateMode::Continuous);
    assert_eq!(config.frame_render_mode, FrameRenderMode::Continuous);
    assert_eq!(
        config.web_canvas_resize_policy,
        WebCanvasResizePolicy::Browser
    );
}

#[test]
fn settings_provider_from_value_table_empty() {
    let table = Table::new();
    let config = PlayerConfig::from_value_table(&table).unwrap();
    assert_eq!(config, PlayerConfig::default());
}

#[test]
fn settings_provider_round_trip() {
    let config = PlayerConfig {
        default_width: 3840,
        default_height: 2160,
        fullscreen_mode: FullscreenMode::Borderless,
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        vsync: true,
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
    };
    let table = config.to_value_table().unwrap();
    let restored = PlayerConfig::from_value_table(&table).unwrap();
    assert_eq!(config, restored);
}

#[test]
fn settings_provider_has_no_companion() {
    assert!(!PlayerConfig::has_companion());
}

#[test]
fn enum_serde_lowercase() {
    let config = PlayerConfig {
        fullscreen_mode: FullscreenMode::Borderless,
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
    assert_eq!(
        FrameUpdateMode::from_u8(0),
        Some(FrameUpdateMode::Continuous)
    );
    assert_eq!(FrameUpdateMode::from_u8(1), Some(FrameUpdateMode::OnDemand));
    assert_eq!(FrameUpdateMode::from_u8(2), None);
    assert_eq!(
        FrameRenderMode::from_u8(0),
        Some(FrameRenderMode::Continuous)
    );
    assert_eq!(FrameRenderMode::from_u8(1), Some(FrameRenderMode::OnDemand));
    assert_eq!(FrameRenderMode::from_u8(2), None);
}

#[test]
fn applying_player_settings_updates_the_existing_frame_demand() {
    let mut world = acacia_ecs::World::new();
    let demand = FrameDemand::default();
    world.insert_resource(demand.clone());
    let config = PlayerConfig {
        frame_update_mode: FrameUpdateMode::OnDemand,
        frame_render_mode: FrameRenderMode::OnDemand,
        ..PlayerConfig::default()
    };

    let apply = config.prepare_apply(&world).unwrap();
    apply(&mut world);

    assert_eq!(demand.update_mode(), FrameUpdateMode::OnDemand);
    assert_eq!(demand.render_mode(), FrameRenderMode::OnDemand);
    assert_eq!(
        world.resource::<PlayerConfig>().frame_update_mode,
        FrameUpdateMode::OnDemand
    );
}
