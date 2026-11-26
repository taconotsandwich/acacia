// -----------------------------------------------------------------------
// Keyframe animations on a mounted document: what a restyle starts, what a
// frame writes from it, and what shows through when it writes nothing.
// -----------------------------------------------------------------------

/// A canvas whose only sheet declares one fade, and whose one node has
/// nothing outstanding to redo.
fn fading_canvas(css: &str) -> MountedUiInstance {
    let mut state = settled_canvas();
    state.stylesheets = vec![acacia_ui_style::parse_stylesheet(css).expect("the sheet parses")];
    state
}

/// The style of an element running `name` once over a second, from an
/// underlying opacity of `opacity`.
fn declaring(name: &str, opacity: f32) -> acacia_ui_style::ComputedStyle {
    let mut style = acacia_ui_style::ComputedStyle {
        opacity,
        ..Default::default()
    };
    style.animation_name = vec![Some(name.to_owned())];
    style.animation_duration = vec![1.0];
    style.animation_timing_function = vec![acacia_ui_style::TimingFunction::Linear];
    style
}

/// Mount `style` on the canvas's one node at `time_secs`, as a restyle does.
fn mount_at(state: &mut MountedUiInstance, style: &acacia_ui_style::ComputedStyle, time_secs: f64) {
    state.nodes[0].computed_style = style.clone();
    mount_for_node(
        state,
        0,
        style,
        acacia_ui_style::MediaEnvironment::default(),
        time_secs,
    );
}

/// The opacity the canvas's one node shows at `time_secs`.
fn opacity_at(state: &mut MountedUiInstance, time_secs: f64) -> f32 {
    tick_animations_for_canvas(state, time_secs);
    state.nodes[0].computed_style.opacity
}

const FADE: &str = "@keyframes fade { from { opacity: 0; } to { opacity: 1; } }";

#[test]
pub(super) fn an_element_that_names_a_rule_runs_what_the_rule_says() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 1.0), 0.0);

    assert_eq!(state.animations[&0].len(), 1);
    assert_eq!(opacity_at(&mut state, 0.0), 0.0);
    assert_eq!(opacity_at(&mut state, 0.25), 0.25);
    assert_eq!(opacity_at(&mut state, 0.75), 0.75);
}

/// A property a rule first writes part way through moves there from the value
/// the cascade gave it, which is what makes an animation compose with the
/// style under it rather than replace it.
#[test]
fn an_animation_starts_from_the_style_the_cascade_settled() {
    let mut state = fading_canvas("@keyframes half { 50% { opacity: 1; } }");
    mount_at(&mut state, &declaring("half", 0.5), 0.0);

    assert_eq!(opacity_at(&mut state, 0.0), 0.5);
    assert_eq!(opacity_at(&mut state, 0.25), 0.75);
    assert_eq!(opacity_at(&mut state, 0.75), 0.75);
}

#[test]
fn an_animation_that_fills_nothing_leaves_the_cascaded_value_showing() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 0.25), 0.0);

    assert_eq!(opacity_at(&mut state, 0.5), 0.5, "half way through the run");
    assert_eq!(
        opacity_at(&mut state, 2.0),
        0.25,
        "and the cascaded value once the run is over"
    );
}

#[test]
fn a_delay_leaves_the_cascaded_value_showing_until_it_starts() {
    let mut state = fading_canvas(FADE);
    let mut style = declaring("fade", 0.25);
    style.animation_delay = vec![0.5];
    mount_at(&mut state, &style, 0.0);

    assert_eq!(opacity_at(&mut state, 0.25), 0.25);
    assert_eq!(opacity_at(&mut state, 0.75), 0.25, "a quarter into the run");
}

#[test]
fn a_forwards_fill_keeps_what_the_last_run_ended_on() {
    let mut state = fading_canvas(FADE);
    let mut style = declaring("fade", 0.25);
    style.animation_fill_mode = vec![acacia_ui_style::FillMode::Forwards];
    mount_at(&mut state, &style, 0.0);

    assert_eq!(opacity_at(&mut state, 2.0), 1.0);
}

/// A restyle rebuilds the list from the declarations, so it says both what
/// keeps running and what stops.
#[test]
fn a_restyle_that_leaves_the_name_in_place_does_not_restart_the_run() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 1.0), 0.0);
    assert_eq!(opacity_at(&mut state, 0.5), 0.5);

    // The same animation, declared again half a second in.
    mount_at(&mut state, &declaring("fade", 1.0), 0.5);
    assert_eq!(
        opacity_at(&mut state, 0.75),
        0.75,
        "the clock is the one the animation started on"
    );
}

#[test]
fn a_restyle_that_stops_naming_it_stops_it() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 0.25), 0.0);
    assert_eq!(opacity_at(&mut state, 0.5), 0.5);

    let settled = acacia_ui_style::ComputedStyle {
        opacity: 0.25,
        ..Default::default()
    };
    mount_at(&mut state, &settled, 0.5);
    assert!(state.animations.is_empty(), "nothing is left running");
    assert_eq!(opacity_at(&mut state, 0.75), 0.25);
}

#[test]
fn a_name_no_sheet_declares_runs_nothing() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("nowhere", 0.25), 0.0);

    assert!(state.animations.is_empty());
    assert_eq!(opacity_at(&mut state, 0.5), 0.25);
}

/// The reader's answer to `prefers-reduced-motion` is honoured the way
/// transitions honour it: with the values, and none of the movement.
#[test]
fn less_motion_leaves_the_values_the_cascade_settled() {
    let mut state = fading_canvas(FADE);
    let style = declaring("fade", 0.25);
    state.nodes[0].computed_style = style.clone();
    mount_for_node(
        &mut state,
        0,
        &style,
        acacia_ui_style::MediaEnvironment {
            reduced_motion: true,
            ..Default::default()
        },
        0.0,
    );

    assert!(state.animations.is_empty());
    assert_eq!(opacity_at(&mut state, 0.5), 0.25);
}

#[test]
fn a_paused_animation_stands_where_it_stopped() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 1.0), 0.0);
    assert_eq!(opacity_at(&mut state, 0.25), 0.25);

    let mut paused = declaring("fade", 1.0);
    paused.animation_play_state = vec![acacia_ui_style::PlayState::Paused];
    mount_at(&mut state, &paused, 0.25);
    assert_eq!(opacity_at(&mut state, 0.9), 0.25, "the clock is stopped");

    mount_at(&mut state, &declaring("fade", 1.0), 1.0);
    assert_eq!(
        opacity_at(&mut state, 1.25),
        0.5,
        "and carries on from where it stopped rather than from where it would have been"
    );
}

/// A promoted property is carried by the compositor for as long as the
/// animation is moving it: a key inside a run ends a segment, not a run.
#[test]
fn a_promoted_property_is_carried_until_the_animation_stops() {
    let mut state = fading_canvas("@keyframes pulse { 50% { opacity: 0; } }");
    mount_at(&mut state, &declaring("pulse", 1.0), 0.0);

    assert_eq!(opacity_at(&mut state, 0.25), 0.5);
    assert_eq!(state.compositor_opacity.get(&0).copied(), Some(0.5));
    assert!(
        !state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY),
        "a promoted property costs no repaint while it moves"
    );

    assert_eq!(
        opacity_at(&mut state, 0.5),
        0.0,
        "the key the run passes through"
    );
    assert_eq!(
        state.compositor_opacity.get(&0).copied(),
        Some(0.0),
        "which is not the end of the animation"
    );

    assert_eq!(opacity_at(&mut state, 1.5), 1.0, "the cascaded value is back");
    assert!(
        state.compositor_opacity.is_empty(),
        "the compositor hands the value back for the final paint"
    );
    assert!(state.nodes[0].dirty.intersects(DirtyFlags::PAINT_DIRTY));
}

/// A run that is over writes what it already wrote, so a node that has
/// stopped moving is not asked to paint again every frame.
#[test]
fn a_settled_animation_costs_the_frame_nothing() {
    let mut state = fading_canvas("@keyframes grow { to { width: 40px; } }");
    let mut style = declaring("grow", 1.0);
    style.width = acacia_ui_style::LengthPercentageAuto::Px(10.0);
    style.animation_fill_mode = vec![acacia_ui_style::FillMode::Forwards];
    mount_at(&mut state, &style, 0.0);

    tick_animations_for_canvas(&mut state, 2.0);
    assert_eq!(
        state.nodes[0].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0)
    );
    assert!(
        state.nodes[0].dirty.intersects(DirtyFlags::LAYOUT_DIRTY),
        "the frame it stops on still has to lay the value out"
    );

    state.nodes[0].dirty = DirtyFlags::empty();
    tick_animations_for_canvas(&mut state, 3.0);
    assert!(
        state.nodes[0].dirty.is_empty(),
        "a value that has not changed costs nothing"
    );
}

/// `state` mounted in a world an on-demand host runs, with the frame every
/// host starts with already taken.
fn on_demand_canvas(state: MountedUiInstance) -> (World, acacia_app::FrameDemand) {
    let mut world = World::new();
    let canvas = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(canvas, state);
    world.insert_resource(store);
    world.insert_resource(acacia_app::Time::new());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    demand.take_work();
    world.insert_resource(demand.clone());
    (world, demand)
}

/// Whether a frame run `advance_secs` after the last one asks for another.
fn asks_for_another_frame(
    world: &mut World,
    demand: &acacia_app::FrameDemand,
    advance_secs: f32,
) -> bool {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(advance_secs);
    ui_animation_system(world);
    ui_transition_system(world);
    ui_motion_frame_system(world);
    demand.take_work().render
}

/// A canvas moves on its own clock, so nothing but the canvas itself can ask
/// an on-demand host for the frames that move it.
#[test]
fn a_running_animation_asks_for_frames_until_it_is_over() {
    let mut state = fading_canvas(FADE);
    let mut style = declaring("fade", 1.0);
    style.animation_delay = vec![0.5];
    mount_at(&mut state, &style, 0.0);
    let (mut world, demand) = on_demand_canvas(state);

    assert!(
        asks_for_another_frame(&mut world, &demand, 0.25),
        "waiting out its delay"
    );
    assert!(
        asks_for_another_frame(&mut world, &demand, 0.75),
        "half way through its run"
    );
    assert!(
        !asks_for_another_frame(&mut world, &demand, 1.0),
        "over, and filling nothing"
    );
}

#[test]
fn a_running_transition_asks_for_frames_until_it_is_over() {
    let mut state = settled_canvas();
    state.transitions.insert(
        0,
        vec![running(
            "opacity",
            transition::AnimatableValue::Float(0.0),
            transition::AnimatableValue::Float(1.0),
            0.0,
        )],
    );
    let (mut world, demand) = on_demand_canvas(state);

    assert!(asks_for_another_frame(&mut world, &demand, 0.5));
    assert!(!asks_for_another_frame(&mut world, &demand, 1.0));
}
