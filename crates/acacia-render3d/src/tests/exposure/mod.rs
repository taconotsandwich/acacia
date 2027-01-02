use super::*;
use acacia_core::engine::EntityBits;

mod zone;

fn close(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() <= expected.abs().max(1.0) * 1e-5
}

#[test]
fn automatic_exposure_meters_middle_grey_within_its_range() {
    let settings = ExposureSettings::default();
    // A view averaging 128 cd/m2, a bright overcast day, meters at EV100 10.
    assert_eq!(settings.automatic_target_ev100(7.0), 10.0);
    assert_eq!(settings.automatic_target_ev100(-20.0), -4.0);
    assert_eq!(settings.automatic_target_ev100(30.0), 18.0);
    assert_eq!(settings.automatic_target_ev100(f32::NAN), -4.0);

    let swapped = ExposureSettings {
        min_ev100: 12.0,
        max_ev100: 2.0,
        ..settings
    };
    assert_eq!(swapped.ev100_range(), (2.0, 12.0));
    assert_eq!(swapped.automatic_target_ev100(-1.0), 2.0);
    let unset = ExposureSettings {
        min_ev100: f32::NAN,
        max_ev100: f32::INFINITY,
        ..settings
    };
    assert_eq!(unset.ev100_range(), (-4.0, 18.0));
}

#[test]
fn automatic_exposure_adapts_at_the_speed_of_its_direction() {
    let settings = ExposureSettings::default();
    // Brightening at 3 per second for 25 ms closes 1 - e^-0.075 of the gap.
    let brighter = settings.adapted_ev100(Some(0.0), 10.0, 0.025);
    assert!(close(brighter, 10.0 * (1.0 - (-0.075f32).exp())), "{brighter}");
    // Darkening at 1 per second closes 1 - e^-0.025 of it.
    let darker = settings.adapted_ev100(Some(10.0), 0.0, 0.025);
    assert!(close(darker, 10.0 * (-0.025f32).exp()), "{darker}");

    // The first measurement exposes for the view at once.
    assert_eq!(settings.adapted_ev100(None, 7.5, 0.016), 7.5);
    assert_eq!(settings.adapted_ev100(Some(f32::NAN), 7.5, 0.016), 7.5);
    // A long frame adapts as far as a thirtieth of a second does.
    let hitch = settings.adapted_ev100(Some(0.0), 10.0, 2.0);
    assert!(close(hitch, 10.0 * (1.0 - (-0.1f32).exp())), "{hitch}");
    // No time, or time that is not a number, does not move it.
    assert_eq!(settings.adapted_ev100(Some(4.0), 10.0, 0.0), 4.0);
    assert_eq!(settings.adapted_ev100(Some(4.0), 10.0, -1.0), 4.0);
    assert_eq!(settings.adapted_ev100(Some(4.0), 10.0, f32::NAN), 4.0);
}

#[test]
fn metered_fractions_are_ordered_shares_of_the_points() {
    let settings = ExposureSettings::default();
    assert_eq!(settings.metered_fractions(), (0.1, 0.9));
    let odd = ExposureSettings {
        low_percent: 120.0,
        high_percent: f32::NAN,
        ..settings
    };
    assert_eq!(odd.metered_fractions(), (0.9, 1.0));
}

fn decode(table: &Table) -> Result<ExposureSettings, NodeError> {
    ExposureSettings::decode_group("Camera3D", "Exposure", table)
}

#[test]
fn a_camera_without_an_exposure_mode_takes_the_project_default() {
    assert_eq!(decode(&Table::new()).unwrap(), ExposureSettings::default());
    assert_eq!(ExposureSettings::default().mode, None);

    let mut table = Table::new();
    for (name, mode) in [
        ("ProjectDefault", None),
        ("Fixed", Some(ExposureMode::Fixed)),
        ("Automatic", Some(ExposureMode::Automatic)),
        ("Physical", Some(ExposureMode::Physical)),
    ] {
        table.insert("ExposureMode".to_string(), Value::String(name.to_string()));
        assert_eq!(decode(&table).unwrap().mode, mode, "{name}");
    }
    table.insert("ExposureMode".to_string(), Value::String("Manual".into()));
    assert!(decode(&table).is_err());
    table.insert("ExposureMode".to_string(), Value::Integer(1));
    assert!(decode(&table).is_err());
}

#[test]
fn exposure_settings_round_trip_through_a_node_file() {
    let settings = ExposureSettings {
        mode: Some(ExposureMode::Automatic),
        ev100: 9.0,
        compensation: -0.5,
        min_ev100: 1.0,
        max_ev100: 14.0,
        dark_to_light_speed: 2.0,
        light_to_dark_speed: 0.5,
        metering: ExposureMetering::Spot,
        low_percent: 5.0,
        high_percent: 95.0,
    };
    let mut table = Table::new();
    ExposureSettings::encode_group(&settings, "Exposure", &mut table);
    assert_eq!(decode(&table).unwrap(), settings);

    let keys = ExposureSettings::group_fields("Exposure", "Exposure")
        .into_iter()
        .map(|field| field.name)
        .collect::<Vec<_>>();
    let mut written = table.keys().cloned().collect::<Vec<_>>();
    let mut described = keys.clone();
    written.sort();
    described.sort();
    assert_eq!(written, described, "every described key is written");

    let mut unset = Table::new();
    ExposureSettings::encode_group(&ExposureSettings::default(), "Exposure", &mut unset);
    assert_eq!(
        unset.get("ExposureMode").and_then(Value::as_str),
        Some("ProjectDefault")
    );
}

fn camera(mode: Option<ExposureMode>) -> Camera3D {
    let mut camera = Camera3D::default();
    camera.exposure.mode = mode;
    camera.exposure.ev100 = 12.0;
    camera
}

fn project_default(world: &mut World, mode: ExposureMode) {
    world.insert_resource(AcaciaRenderPipelineAsset {
        default_camera3d_exposure_mode: mode,
        ..AcaciaRenderPipelineAsset::default()
    });
}

#[test]
fn camera_exposure_resolves_its_mode_and_ev100() {
    let entity = Entity::new(7, 1);
    let mut world = World::new();

    // No project settings: an unset mode is Fixed, at the authored EV100.
    let fixed = camera_3d_exposure(&world, entity, &camera(None));
    assert_eq!(fixed.mode, ExposureMode::Fixed);
    assert_eq!(fixed.ev100, 12.0);
    assert!(close(fixed.pre_exposure, 1.0 / (1.2 * 4096.0)));

    // The project default reaches the cameras that set none.
    project_default(&mut world, ExposureMode::Automatic);
    let unmeasured = camera_3d_exposure(&world, entity, &camera(None));
    assert_eq!(unmeasured.mode, ExposureMode::Automatic);
    assert_eq!(unmeasured.ev100, 12.0, "the authored EV100 until it measures");

    let mut automatic = AutomaticExposure::default();
    automatic.set(entity, 5.0);
    world.insert_resource(automatic);
    let adapted = camera_3d_exposure(&world, entity, &camera(None));
    assert_eq!(adapted.ev100, 5.0);
    assert!(close(adapted.pre_exposure, 1.0 / (1.2 * 32.0)));
    let other = camera_3d_exposure(&world, Entity::new(8, 1), &camera(None));
    assert_eq!(other.ev100, 12.0, "each camera adapts on its own");

    // A camera's own mode wins over the project's.
    let own = camera_3d_exposure(&world, entity, &camera(Some(ExposureMode::Fixed)));
    assert_eq!((own.mode, own.ev100), (ExposureMode::Fixed, 12.0));
}

#[test]
fn physical_exposure_cuts_the_shutter_to_the_world_frame() {
    let entity = Entity::new(3, 1);
    let mut world = World::new();
    let mut physical = camera(Some(ExposureMode::Physical));
    physical.lens.aperture = 2.8;
    physical.shutter_time = 1.0 / 50.0;
    physical.iso = 100.0;
    let at_50 = (2.8f32 * 2.8 * 50.0).log2();
    assert!(close(camera_3d_exposure(&world, entity, &physical).ev100, at_50));

    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0 / 60.0);
    world.insert_resource(time);
    let at_60 = (2.8f32 * 2.8 * 60.0).log2();
    assert!(close(camera_3d_exposure(&world, entity, &physical).ev100, at_60));

    physical.lens.aperture = 0.0;
    assert_eq!(camera_3d_exposure(&world, entity, &physical).ev100, 12.0);
}

fn spawn(world: &mut World, mode: Option<ExposureMode>) -> Entity {
    world.register_component::<Camera3D>("Camera3D");
    let entity = world.spawn();
    world.add_component(entity, camera(mode));
    entity
}

fn adapted(world: &World, camera: Entity) -> Option<f32> {
    world.get_resource::<AutomaticExposure>()?.ev100(camera)
}

#[test]
fn automatic_cameras_adapt_to_what_their_views_metered() {
    let mut world = World::new();
    project_default(&mut world, ExposureMode::Automatic);
    let follows = spawn(&mut world, None);
    let unmeasured = spawn(&mut world, Some(ExposureMode::Automatic));
    let fixed = spawn(&mut world, Some(ExposureMode::Fixed));
    let inactive = spawn(&mut world, None);
    world.set_active(inactive, false);

    // Without a clock a camera exposes for what it metered at once.
    adapt_automatic_exposure(&mut world, |camera, _| (camera != unmeasured).then_some(7.0));
    assert_eq!(adapted(&world, follows), Some(10.0));
    for camera in [unmeasured, fixed, inactive] {
        assert_eq!(adapted(&world, camera), None, "{camera:?}");
    }

    // With one it follows the view at the speed of the direction.
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0 / 60.0);
    world.insert_resource(time);
    adapt_automatic_exposure(&mut world, |_, _| Some(-1.0));
    let darker = 10.0 - 8.0 * (1.0 - (-1.0f32 / 60.0).exp());
    assert!(close(adapted(&world, follows).unwrap(), darker));
    assert_eq!(adapted(&world, unmeasured), Some(2.0));
    // A frame whose views measured nothing new keeps what it adapted to.
    adapt_automatic_exposure(&mut world, |_, _| None);
    assert!(close(adapted(&world, follows).unwrap(), darker));

    // A camera that stops being Automatic forgets it.
    world.get_component_mut::<Camera3D>(follows).unwrap().exposure.mode = Some(ExposureMode::Physical);
    adapt_automatic_exposure(&mut world, |_, _| Some(7.0));
    assert_eq!(adapted(&world, follows), None);
}
