use acacia_core::Vector2Int;
use acacia_ecs::World;
use acacia_events::{EngineEventQueue, EventBlock, EventId, EventPhase};

use super::*;

fn monitor(name: &str, is_primary: bool) -> MonitorInfo {
    MonitorInfo {
        name: name.to_string(),
        position: Some(Vector2Int::ZERO),
        width: 2560,
        height: 1440,
        scale_factor: 1.0,
        refresh_rate_millihertz: Some(144_000),
        is_primary,
        video_modes: vec![VideoMode {
            width: 2560,
            height: 1440,
            refresh_rate_millihertz: 144_000,
        }],
    }
}

fn changes(world: &World) -> Vec<MonitorsChangedEvent> {
    world
        .read_events::<MonitorsChangedEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default()
}

#[test]
fn a_monitor_nothing_is_said_of_is_unscaled_and_lists_no_modes() {
    let monitor = MonitorInfo::default();

    assert_eq!(monitor.name, "");
    assert_eq!(monitor.position, None);
    assert_eq!((monitor.width, monitor.height), (0, 0));
    assert_eq!(monitor.scale_factor, 1.0);
    assert_eq!(monitor.refresh_rate_millihertz, None);
    assert!(!monitor.is_primary);
    assert!(monitor.video_modes.is_empty());
}

#[test]
fn nothing_is_listed_before_a_backend_reports() {
    let monitors = Monitors::default();

    assert!(monitors.list().is_empty());
    assert_eq!(monitors.generation(), 0);
    assert_eq!(monitors.find("DP-1"), None);
    assert_eq!(monitors.primary(), None);
}

#[test]
fn a_report_lists_the_monitors_in_the_platforms_order() {
    let mut world = World::new();
    let list = vec![monitor("HDMI-1", false), monitor("DP-1", true)];

    assert!(report_monitors(&mut world, list.clone()));

    let monitors = world.resource::<Monitors>();
    assert_eq!(monitors.list(), list);
    assert_eq!(monitors.generation(), 1);
    assert_eq!(monitors.find("DP-1"), Some(&list[1]));
    assert_eq!(monitors.find("dp-1"), None);
    assert_eq!(monitors.primary(), Some(&list[1]));
}

#[test]
fn a_platform_that_names_no_primary_has_none() {
    let mut world = World::new();
    report_monitors(&mut world, vec![monitor("DP-1", false), monitor("DP-2", false)]);

    assert_eq!(world.resource::<Monitors>().primary(), None);
}

#[test]
fn the_first_report_counts_as_a_change_even_when_it_lists_nothing() {
    let mut world = World::new();

    assert!(report_monitors(&mut world, Vec::new()));

    assert_eq!(world.resource::<Monitors>().generation(), 1);
    world.swap_events();
    assert_eq!(changes(&world), [MonitorsChangedEvent { generation: 1 }]);
}

#[test]
fn only_a_report_that_differs_moves_the_generation_and_tells_scripts() {
    let mut world = World::new();
    let one = vec![monitor("DP-1", true)];
    let two = vec![monitor("DP-1", true), monitor("HDMI-1", false)];

    assert!(report_monitors(&mut world, one.clone()));
    assert!(!report_monitors(&mut world, one));
    assert_eq!(world.resource::<Monitors>().generation(), 1);
    assert!(report_monitors(&mut world, two.clone()));

    {
        let monitors = world.resource::<Monitors>();
        assert_eq!(monitors.generation(), 2);
        assert_eq!(monitors.list(), two);
    }
    world.swap_events();
    assert_eq!(
        changes(&world),
        [
            MonitorsChangedEvent { generation: 1 },
            MonitorsChangedEvent { generation: 2 }
        ]
    );
}

fn published(world: &World) -> Vec<(u16, u8, u64)> {
    world
        .resource::<EngineEventQueue>()
        .iter_from(EventBlock::CORE_MASK, 0)
        .map(|entry| (entry.record.event_id, entry.record.phase, entry.record.u64_aux))
        .collect()
}

#[test]
fn the_changes_of_one_frame_reach_the_event_queue_as_the_last_generation() {
    let mut world = World::new();
    world.insert_resource(EngineEventQueue::new());
    let id = EventId::MONITORS_CHANGED.value();
    let phase = EventPhase::Update.as_u8();

    report_monitors(&mut world, vec![monitor("DP-1", true)]);
    assert_eq!(published(&world), [(id, phase, 1)]);

    report_monitors(&mut world, Vec::new());
    assert_eq!(published(&world), [(id, phase, 2)]);

    report_monitors(&mut world, Vec::new());
    assert_eq!(published(&world), [(id, phase, 2)]);
}

#[test]
fn a_changed_mode_of_a_listed_monitor_is_a_change() {
    let mut world = World::new();
    let before = monitor("DP-1", true);
    let after = MonitorInfo {
        width: 1920,
        height: 1080,
        ..before.clone()
    };
    report_monitors(&mut world, vec![before]);

    assert!(report_monitors(&mut world, vec![after]));
    assert_eq!(world.resource::<Monitors>().generation(), 2);
}
