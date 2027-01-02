use super::*;
use crate::script_session::RUST_SCRIPT_SESSION;

#[crate::script::controls("JumpControls.acaciadata")]
struct JumpControls;

fn jump_input() -> Input {
    let config = crate::config::InputConfig::from_asset_toml(include_str!("JumpControls.acaciadata")).unwrap();
    crate::tests::resource_from_asset(&config).unwrap().into_input()
}

fn frame(input: Input, keys: &[&str]) -> Input {
    let mut state = InputState::from_input(input);
    state.drive_keyboard_held(keys);
    state.resolve_current_raw_state(0.125);
    state.into_input()
}

fn time_at(tick: u64) -> Time {
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).set_fixed_tick_count(tick);
    time
}

#[test]
fn a_rust_script_reads_each_press_once_at_a_fixed_step() {
    let mut input = jump_input();
    let user = input.primary_user();
    let reader = input
        .subscribe_fixed_step::<jump_controls::GameplayFrame>(user)
        .unwrap();

    let mut input = frame(input, &["Space"]);
    let step = reader.read(&mut input, &time_at(4)).unwrap();
    assert_eq!(step.tick, 4);
    assert!(step.jump.is_pressed);
    assert_eq!(step.jump.press_count, 1);

    let step = reader.read(&mut input, &time_at(5)).unwrap();
    assert_eq!(step.jump.press_count, 0, "a press reaches the reader once");

    assert!(input.unsubscribe_fixed_step(reader));
    let missing = InputFixedStepReader::<jump_controls::GameplayFrame> {
        reader: 0,
        frame: PhantomData,
    };
    assert_eq!(
        missing.read(&mut input, &time_at(6)).err(),
        Some(FixedFrameError::InvalidReader)
    );
}

#[test]
fn a_subscription_names_a_user_that_exists() {
    let mut input = jump_input();
    let missing = InputUser::from_index(7).unwrap();
    assert_eq!(
        input
            .subscribe_fixed_step::<jump_controls::GameplayFrame>(missing)
            .err(),
        Some(FixedFrameError::InvalidUser)
    );
}

#[test]
fn ending_the_rust_session_releases_its_readers_only() {
    let mut input = jump_input();
    let user = input.primary_user();
    let map = jump_controls::Gameplay::MAP.id();
    let rust = input
        .subscribe_fixed_step::<jump_controls::GameplayFrame>(user)
        .unwrap();
    let owned = InputState::of_mut(&mut input)
        .allocate_fixed_reader(user, map, None)
        .unwrap();
    let managed = InputState::of_mut(&mut input)
        .allocate_fixed_reader(user, map, Some(1))
        .unwrap();

    InputState::of_mut(&mut input).end_script_session(RUST_SCRIPT_SESSION);
    assert_eq!(
        rust.read(&mut input, &time_at(1)).err(),
        Some(FixedFrameError::InvalidReader)
    );
    assert!(InputState::of_mut(&mut input).release_fixed_reader(owned));
    assert!(InputState::of_mut(&mut input).release_fixed_reader(managed));
}
