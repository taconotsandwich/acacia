use super::support::{audio_world, kept, make_audio_handle, written};
use acacia_audio::AudioMemoryCategory;
use acacia_audio::ffi::*;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioMemoryUsage, StatusCode};

const BLANK_USAGE: FfiAudioMemoryUsage = FfiAudioMemoryUsage {
    limit_bytes: 0,
    reserved_bytes: 0,
    peak_bytes: 0,
    rejected_allocations: 0,
};

fn usage(category: i32) -> FfiAudioMemoryUsage {
    let (status, value) = kept(BLANK_USAGE, |out| acacia_audio_memory_usage(category, out));
    assert_eq!(status, StatusCode::Ok);
    value
}

#[test]
fn total_budget_rejects_bank_admission_and_preserves_live_limits() {
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let samples = AudioMemoryCategory::Samples as i32;
        let id = written(|out| {
            // SAFETY: the name is readable for 7 bytes.
            unsafe { acacia_audio_bank_create(b"limited".as_ptr(), 7, out) }
        })
        .unwrap();
        let insert = || {
            // SAFETY: the name is readable for 4 bytes.
            unsafe { acacia_audio_bank_insert_asset(id, b"tone".as_ptr(), 4, asset) }
        };
        assert_eq!(acacia_audio_set_memory_limit(-1, 15), StatusCode::Ok);
        assert_eq!(insert(), StatusCode::PoolFull);
        assert_eq!(usage(-1).reserved_bytes, 0);
        assert_eq!(usage(-1).rejected_allocations, 1);
        assert_eq!(usage(samples).rejected_allocations, 1);
        assert_eq!(acacia_audio_set_memory_limit(-1, 16), StatusCode::Ok);
        assert_eq!(insert(), StatusCode::Ok);
        assert_eq!(usage(-1).reserved_bytes, 16);
        assert_eq!(usage(samples).reserved_bytes, 16);
        assert_eq!(acacia_audio_set_memory_limit(-1, 15), StatusCode::PoolFull);
        assert_eq!(usage(-1).limit_bytes, 16);
        assert_eq!(
            acacia_audio_set_memory_limit(samples, 15),
            StatusCode::PoolFull
        );
        assert_eq!(usage(samples).limit_bytes, u64::MAX);
        assert_eq!(acacia_audio_bank_unload(id), StatusCode::Ok);
        assert_eq!(usage(-1).reserved_bytes, 16);
        release_asset_handle(asset).unwrap();
        assert_eq!(usage(-1).reserved_bytes, 0);
        assert_eq!(usage(-1).peak_bytes, 16);
    })
    .expect("no world is bound");
}

#[test]
fn memory_category_and_pointer_validation_leave_output_and_limits_unchanged() {
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let sentinel = FfiAudioMemoryUsage {
            limit_bytes: 77,
            ..usage(-1)
        };
        for category in [5, -2] {
            let (status, value) = kept(sentinel, |out| acacia_audio_memory_usage(category, out));
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(value.limit_bytes, 77);
        }
        assert_eq!(
            acacia_audio_memory_usage(-1, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_set_memory_limit(5, 0),
            StatusCode::InvalidArgument
        );
        for category in -1..=4 {
            assert_eq!(usage(category).limit_bytes, u64::MAX);
            assert_eq!(
                acacia_audio_set_memory_limit(category, 4096),
                StatusCode::Ok
            );
            assert_eq!(usage(category).limit_bytes, 4096);
        }
    })
    .expect("no world is bound");
}
