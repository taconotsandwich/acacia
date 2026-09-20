use super::*;

#[test]
fn every_registry_panel_binds_its_sinks() {
    assert_eq!(verify_panel_sink_bindings(), Ok(()));

    let without_sinks: Vec<&str> = PANEL_SINKS
        .iter()
        .filter(|binding| binding.setters.is_empty())
        .map(|binding| binding.id)
        .collect();
    assert_eq!(
        without_sinks,
        vec![panels::GAME_VIEW, panels::GRAPH, panels::PROFILER],
        "only the live-telemetry panels may bind no sink"
    );
}
