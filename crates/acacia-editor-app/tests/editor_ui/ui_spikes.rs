#[path = "../../examples/ui_spikes/main.rs"]
mod workload;

#[test]
fn the_orbit_to_profiler_session_drives_every_window() {
    workload::check();
}
