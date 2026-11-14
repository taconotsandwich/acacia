// -----------------------------------------------------------------------
// Frame demand: an on-demand host draws only when something asks it to, so
// what a script is still owed asks for the frame that hands it over, and a
// settled frame asks for nothing.
// -----------------------------------------------------------------------

use std::time::Duration;

use acacia_app::{FrameDemand, FrameRenderMode, FrameUpdateMode, FrameWork};

/// One whole frame: an update and the render that shows it.
const ONE_FRAME: FrameWork = FrameWork {
    update: true,
    render: true,
};

/// Nothing asked for.
const NO_FRAME: FrameWork = FrameWork {
    update: false,
    render: false,
};

/// Put an on-demand host behind `world`, with the frame every host starts
/// with already taken, and hand back the demand that host reads.
fn on_demand(world: &mut World) -> FrameDemand {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    world.insert_resource(demand.clone());
    demand
}

#[test]
fn a_settled_frame_asks_for_no_other() {
    let (mut world, _canvas) = world(BOUND);
    let demand = on_demand(&mut world);

    frame(&mut world);
    assert_eq!(demand.take_work(), NO_FRAME);
    frame(&mut world);
    assert_eq!(demand.take_work(), NO_FRAME);
}

#[test]
fn a_binding_write_asks_for_the_frame_its_result_is_read_on() {
    let (mut world, canvas) = world(BOUND);
    let demand = on_demand(&mut world);

    let document_instance = collection_instance(&world, canvas);
    queue(&mut world, |commands| {
        let value = commands.text_value("9");
        commands.set_binding(document_instance, UiBindingId::from_name("score"), value)
    });
    frame(&mut world);
    assert_eq!(
        demand.take_work(),
        ONE_FRAME,
        "the script reads the result, and the screen shows the text, on the next frame"
    );

    frame(&mut world);
    assert_eq!(
        demand.take_work(),
        NO_FRAME,
        "once the result is read nothing more is owed"
    );
}

#[test]
fn an_action_raised_after_publication_asks_for_the_frame_that_publishes_it() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let demand = on_demand(&mut world);

    // A pass later in the frame than publication -- a popup closing, say --
    // raises an action the script has not been handed yet.
    early(&mut world);
    push_click(&mut world, canvas, go);
    ui_script_snapshot_system(&mut world);
    assert_eq!(demand.take_work(), ONE_FRAME);

    frame(&mut world);
    let events = published(&world);
    assert_eq!(events.len(), 1, "the next frame hands the action over");
    assert_eq!(events[0].what(), (UiEventId::Click, UiEventPhase::End));
    assert_eq!(demand.take_work(), NO_FRAME);
}

#[test]
fn a_frame_a_script_asks_for_ahead_reaches_the_host_once() {
    let (mut world, _canvas) = world(BOUND);
    let demand = on_demand(&mut world);

    queue(&mut world, |commands| {
        commands.request_frame_after(Duration::from_secs(9));
        commands.request_frame_after(Duration::from_secs(3));
    });
    frame(&mut world);
    let remaining = demand
        .time_until_timed_frame()
        .expect("the host holds the frame the script asked for");
    assert!(
        remaining > Duration::from_secs(2) && remaining <= Duration::from_secs(3),
        "the earliest request wins: {remaining:?}"
    );
    assert_eq!(
        demand.take_work(),
        NO_FRAME,
        "nothing is owed before the delay runs out"
    );
    assert_eq!(
        queue(&mut world, |commands| commands.take_frame_request()),
        None,
        "the request is handed over once"
    );
}
