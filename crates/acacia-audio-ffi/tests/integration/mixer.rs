//! Mixer bus volume, mute and pause.

use acacia_audio_ffi::{
    FFI_ERROR_BOOL, acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_volume,
    acacia_audio_mixer_set_bus_muted, acacia_audio_mixer_set_bus_volume,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{kept, mixer_world};

#[test]
fn bus_cost_reads_valid_buses_without_writing_on_failure() {
    use acacia_audio_ffi::acacia_audio_mixer_get_bus_cost;
    use acacia_audio_ffi::ffi_types::FfiAudioBusCpuCost;
    use acacia_scripting_core::abi::Out;
    let (mut world, _rx) = mixer_world();
    let zero = FfiAudioBusCpuCost {
        exclusive_avg_micros: 0,
        exclusive_max_micros: 0,
        inclusive_avg_micros: 0,
        inclusive_max_micros: 0,
        exclusive_window: 0,
        exclusive_measurements: 0,
        inclusive_window: 0,
        inclusive_measurements: 0,
    };
    let marked = FfiAudioBusCpuCost {
        inclusive_max_micros: 123,
        ..zero
    };
    enter_world(&mut world, |_| {
        assert_eq!(
            kept(marked, |out| acacia_audio_mixer_get_bus_cost(1, out)),
            (StatusCode::Ok, zero)
        );
        assert_eq!(
            kept(marked, |out| acacia_audio_mixer_get_bus_cost(999, out)),
            (StatusCode::InvalidArgument, marked)
        );
        assert_eq!(
            acacia_audio_mixer_get_bus_cost(1, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        kept(marked, |out| acacia_audio_mixer_get_bus_cost(1, out)),
        (StatusCode::InternalError, marked)
    );
}

#[test]
fn bus_volume_set_and_get() {
    let (mut world, rx) = mixer_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_mixer_set_bus_volume(1, 0.5, 200, 3);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_mixer_get_bus_volume(1) - 0.5).abs() < 1e-6);
        let acacia_audio::AudioCommand::SetBusVolume { fade, .. } = rx.try_recv().unwrap() else {
            panic!("expected bus fade");
        };
        assert_eq!(fade, acacia_audio::Fade::s_curve(0.2));
        assert_eq!(
            acacia_audio_mixer_set_bus_volume(1, 0.0, 200, 255),
            StatusCode::InvalidArgument
        );
        assert!(rx.try_recv().is_err());
        assert!((acacia_audio_mixer_get_bus_volume(1) - 0.5).abs() < 1e-6);
    })
    .expect("no world is bound");
}

#[test]
fn bus_mute_set_and_get() {
    let (mut world, _rx) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 0);
        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 1);
    })
    .expect("no world is bound");
}

#[test]
fn bus_solo_roundtrips_and_failed_commands_do_not_change_the_mirror() {
    use acacia_audio_ffi::{acacia_audio_mixer_get_bus_soloed, acacia_audio_mixer_set_bus_soloed};
    let (mut world, rx) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_get_bus_soloed(1), 0);
        assert_eq!(acacia_audio_mixer_set_bus_soloed(1, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_get_bus_soloed(1), 1);
        assert!(matches!(
            rx.recv().unwrap(),
            acacia_audio::AudioCommand::SetBusSolo {
                bus_id: acacia_audio::BusId(1),
                soloed: true
            }
        ));
        assert_eq!(
            acacia_audio_mixer_set_bus_soloed(1, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_set_bus_soloed(999, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_mixer_get_bus_soloed(999), FFI_ERROR_BOOL);
        assert!(rx.is_empty());
        drop(rx);
        assert_eq!(
            acacia_audio_mixer_set_bus_soloed(1, 0),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_mixer_get_bus_soloed(1), 1);
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_mixer_get_bus_soloed(1), FFI_ERROR_BOOL);
    assert_eq!(
        acacia_audio_mixer_set_bus_soloed(1, 0),
        StatusCode::InternalError
    );
}

#[test]
fn no_world_bus_getters_return_error_sentinels() {
    assert!(acacia_audio_mixer_get_bus_volume(0).is_nan());
    assert_eq!(acacia_audio_mixer_get_bus_muted(0), FFI_ERROR_BOOL);
}

#[test]
fn disconnected_queue_returns_pool_full() {
    let (mut world, rx) = mixer_world();
    drop(rx);

    enter_world(&mut world, |_| {
        let status = acacia_audio_mixer_set_bus_volume(1, 0.5, 0, 0);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::PoolFull);
    })
    .expect("no world is bound");
}

#[test]
fn latency_compensation_round_trips_status_and_rejects_invalid_memory_requests() {
    use acacia_audio_ffi::ffi_types::FfiAudioLatencyCompensationStatus;
    use acacia_audio_ffi::{
        acacia_audio_mixer_get_latency_compensation, acacia_audio_mixer_set_latency_compensation,
    };
    use acacia_scripting_core::abi::Out;
    let (mut world, rx) = mixer_world();
    let untouched = FfiAudioLatencyCompensationStatus {
        state: 99,
        budget_frames: 99,
        required_frames: 99,
    };
    let read = |before| {
        kept(before, |out| {
            acacia_audio_mixer_get_latency_compensation(out)
        })
    };
    let status = enter_world(&mut world, |_| {
        let (code, status) = read(untouched);
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(
            (status.state, status.budget_frames, status.required_frames),
            (0, 0, 0)
        );
        assert_eq!(
            acacia_audio_mixer_set_latency_compensation(1024),
            StatusCode::Ok
        );
        let (code, status) = read(untouched);
        assert_eq!(code, StatusCode::Ok);
        assert_eq!(
            (status.state, status.budget_frames, status.required_frames),
            (1, 1024, 0)
        );
        assert!(matches!(
            rx.recv().unwrap(),
            acacia_audio::AudioCommand::SetLatencyCompensation {
                compensation: Some(_)
            }
        ));
        assert_eq!(
            acacia_audio_mixer_set_latency_compensation(u32::MAX),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
        assert_eq!(
            acacia_audio_mixer_get_latency_compensation(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_set_latency_compensation(0),
            StatusCode::Ok
        );
        status
    })
    .expect("no world is bound");
    assert_eq!(read(status), (StatusCode::InternalError, status));
}
