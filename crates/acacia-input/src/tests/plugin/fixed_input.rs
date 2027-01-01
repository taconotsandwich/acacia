#[crate::script::controls("FixedControls.acaciadata")]
struct FixedControls;

type U11Frame = fixed_controls::GameplayFrame;

#[derive(Default)]
struct U11Frames {
    first: Vec<Option<U11Frame>>,
    second: Vec<Option<U11Frame>>,
}

impl Resource for U11Frames {}

struct U11User(crate::InputUser);

impl Resource for U11User {}

fn u11_first_reader(
    mut frames: acacia_ecs::ResMut<U11Frames>,
    user: acacia_ecs::Res<U11User>,
    input: crate::FixedInput<U11Frame>,
) {
    frames.first.push(input.get(user.0).cloned());
}

fn u11_second_reader(
    mut frames: acacia_ecs::ResMut<U11Frames>,
    user: acacia_ecs::Res<U11User>,
    input: crate::FixedInput<U11Frame>,
) {
    frames.second.push(input.get(user.0).cloned());
}

/// A user whose pad presses South in the first update, with fixed steps of
/// `fixed_delta_secs` in updates of one second.
fn u11_app(fixed_delta_secs: f32) -> App {
    let config =
        crate::config::InputConfig::from_asset_toml(include_str!("FixedControls.acaciadata"))
            .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    input.set_provider(Box::new(u9_provider(&[(
        10,
        "Gamepad/South",
        InputValue::Button(true),
    )])));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let mut fixed = acacia_ecs::FixedTimestep::with_fixed_delta(fixed_delta_secs);
    fixed.delta_secs = 1.0;
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(fixed);
    app.add_resource(U11Frames::default());
    app.add_resource(U11User(user));
    app.add_system(Phase::FixedUpdate, u11_first_reader);
    app.add_system(Phase::FixedUpdate, u11_second_reader);
    app
}

fn u11_fire(frames: &[Option<U11Frame>]) -> Vec<(u32, crate::InputButtonState)> {
    frames
        .iter()
        .map(|frame| {
            let frame = frame.as_ref().expect("the user has a frame");
            (frame.tick, frame.fire.clone())
        })
        .collect()
}

#[test]
fn fixed_input_sees_a_press_once_across_two_steps() {
    let mut app = u11_app(0.5);
    app.update();

    let held = crate::InputButtonState {
        is_pressed: true,
        ..Default::default()
    };
    let pressed = crate::InputButtonState {
        was_pressed: true,
        press_count: 1,
        ..held.clone()
    };
    assert_eq!(
        u11_fire(&app.world.resource::<U11Frames>().first),
        vec![(1, pressed), (2, held)]
    );
}

#[test]
fn two_systems_each_see_the_press() {
    let mut app = u11_app(1.0);
    app.update();
    app.update();

    let frames = app.world.resource::<U11Frames>();
    let presses = u11_fire(&frames.first)
        .into_iter()
        .map(|(_, fire)| fire.was_pressed)
        .collect::<Vec<_>>();
    assert_eq!(presses, vec![true, false]);
    assert_eq!(frames.second, frames.first);
}
