use super::*;

#[path = "../../benches/support/audio_processors.rs"]
mod workload;

#[test]
fn managed_audio_processors_render_in_the_native_world_under_gc_pressure() {
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    for on_voice in [false, true] {
        workload::dsp(
            shared_host().runtime(),
            &assembly,
            on_voice,
            true,
            workload::unmeasured,
        );
    }
}

#[test]
fn managed_spatializer_survives_unregister_until_the_voice_is_reclaimed() {
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    workload::spatializer(
        shared_host().runtime(),
        &assembly,
        true,
        workload::unmeasured,
    );
}
