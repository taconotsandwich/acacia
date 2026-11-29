// -----------------------------------------------------------------------
// Keyframe animations on a mounted document: what a restyle starts, what a
// frame writes from it, and what shows through when it writes nothing.
// -----------------------------------------------------------------------

/// A canvas whose only sheet declares one fade, and whose one node has
/// nothing outstanding to redo.
pub fn fading_canvas(css: &str) -> MountedUiInstance {
    let mut state = settled_canvas();
    state.stylesheets = vec![acacia_ui_style::parse_stylesheet(css).expect("the sheet parses")];
    state
}

/// The style of an element running `name` once over a second, from an
/// underlying opacity of `opacity`.
pub fn declaring(name: &str, opacity: f32) -> acacia_ui_style::ComputedStyle {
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
pub fn mount_at(state: &mut MountedUiInstance, style: &acacia_ui_style::ComputedStyle, time_secs: f64) {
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
pub fn opacity_at(state: &mut MountedUiInstance, time_secs: f64) -> f32 {
    tick_animations_for_canvas(state, time_secs);
    state.nodes[0].computed_style.opacity
}

pub const FADE: &str = "@keyframes fade { from { opacity: 0; } to { opacity: 1; } }";

pub fn an_element_that_names_a_rule_runs_what_the_rule_says() {
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 1.0), 0.0);

    assert_eq!(state.animations[&0].len(), 1);
    assert_eq!(opacity_at(&mut state, 0.0), 0.0);
    assert_eq!(opacity_at(&mut state, 0.25), 0.25);
    assert_eq!(opacity_at(&mut state, 0.75), 0.75);
}

/// `state` mounted in a world an on-demand host runs, with the frame every
/// host starts with already taken.
pub fn on_demand_canvas(state: MountedUiInstance) -> (World, acacia_app::FrameDemand) {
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
pub fn asks_for_another_frame(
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
