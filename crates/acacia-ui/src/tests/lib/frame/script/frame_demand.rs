// -----------------------------------------------------------------------
// Frame demand: an on-demand host updates only when something asks it to, so
// a script's request reaches the host and a settled frame asks for nothing.
// -----------------------------------------------------------------------

use std::time::Duration;

use acacia_app::{FrameDemand, FrameRenderMode, FrameUpdateMode, FrameWork};

/// One update, which draws the windows it changes.
const ONE_UPDATE: FrameWork = FrameWork {
    update: true,
    render: false,
    timed: false,
};

/// Nothing asked for.
const NO_FRAME: FrameWork = FrameWork {
    update: false,
    render: false,
    timed: false,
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
fn a_zero_delay_request_asks_for_one_update() {
    let (mut world, canvas) = world(BOUND);
    let demand = on_demand(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        doc.set_binding(UIBindingId::from_name("score"), UIValue::Text("9".into()))
            .unwrap();
        request_update_after(&doc, Duration::ZERO);
    }
    frame(&mut world);
    assert_eq!(
        demand.take_work(),
        ONE_UPDATE,
        "a zero-delay request asks the on-demand host for one update"
    );

    frame(&mut world);
    assert_eq!(
        demand.take_work(),
        NO_FRAME,
        "once the requested update is taken nothing more is owed"
    );
}

#[test]
fn an_update_a_script_asks_for_ahead_reaches_the_host_once() {
    let (mut world, canvas) = world(BOUND);
    let demand = on_demand(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        request_update_after(&doc, Duration::from_secs(9));
        request_update_after(&doc, Duration::from_secs(3));
    }
    frame(&mut world);
    let remaining = demand
        .time_until_timed_update()
        .expect("the host holds the update the script asked for");
    assert!(
        remaining > Duration::from_secs(2) && remaining <= Duration::from_secs(3),
        "the earliest request wins: {remaining:?}"
    );
    assert_eq!(
        demand.take_work(),
        NO_FRAME,
        "nothing is owed before the delay runs out"
    );
}
