use super::support::{MemoryHandle, audio_world, kept, make_audio_handle, runtime_memory, written};
use acacia_audio::{AudioMemoryCategory, AudioState};
use acacia_audio_ffi::ffi_types::FfiAudioMemoryUsage;
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

const BLANK_USAGE: FfiAudioMemoryUsage = FfiAudioMemoryUsage {
    limit_bytes: 0,
    reserved_bytes: 0,
    peak_bytes: 0,
    rejected_allocations: 0,
};

fn usage(category: i32) -> FfiAudioMemoryUsage {
    let memory = runtime_memory();
    let (status, value) = kept(BLANK_USAGE, |out| {
        acacia_audio_memory_usage(memory.0, category, out)
    });
    assert_eq!(status, StatusCode::Ok);
    value
}

fn set_limit(category: i32, bytes: u64) -> StatusCode {
    acacia_audio_set_memory_limit(runtime_memory().0, category, bytes)
}

#[test]
fn total_budget_rejects_bank_admission_and_preserves_live_limits() {
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let samples = AudioMemoryCategory::Samples as i32;
        let dsp = AudioMemoryCategory::Dsp as i32;
        let runtime_baseline = usage(-1).reserved_bytes;
        let id = written(|out| {
            // SAFETY: the name is readable for 7 bytes.
            unsafe { acacia_audio_bank_create(b"limited".as_ptr(), 7, out) }
        })
        .unwrap();
        let initial = usage(-1);
        let baseline = initial.reserved_bytes;
        let insert = |id, asset| {
            // SAFETY: the name is readable for 4 bytes.
            unsafe { acacia_audio_bank_insert_asset(id, b"tone".as_ptr(), 4, asset) }
        };
        assert_eq!(set_limit(-1, baseline + 15), StatusCode::Ok);
        assert_eq!(insert(id, asset), StatusCode::PoolFull);
        assert_eq!(usage(-1).reserved_bytes, baseline);
        assert_eq!(usage(-1).rejected_allocations, 1);
        assert_eq!(usage(dsp).rejected_allocations, 1);
        assert_eq!(usage(samples).rejected_allocations, 0);
        assert_eq!(set_limit(-1, u64::MAX), StatusCode::Ok);
        assert_eq!(insert(id, asset), StatusCode::Ok);
        let retained = usage(-1).reserved_bytes;
        assert!(retained > baseline + 16);
        assert_eq!(usage(samples).reserved_bytes, 16);
        assert_eq!(set_limit(-1, retained), StatusCode::Ok);
        assert_eq!(set_limit(-1, retained - 1), StatusCode::PoolFull);
        assert_eq!(usage(-1).limit_bytes, retained);
        assert_eq!(set_limit(samples, 15), StatusCode::PoolFull);
        assert_eq!(usage(samples).limit_bytes, u64::MAX);
        assert_eq!(acacia_audio_bank_unload(id), StatusCode::Ok);
        let external = usage(-1).reserved_bytes;
        assert!(external > runtime_baseline && external < retained);
        assert_eq!(usage(samples).reserved_bytes, 16);
        release_asset_handle(asset).unwrap();
        assert_eq!(usage(-1).reserved_bytes, runtime_baseline);
        assert_eq!(usage(-1).peak_bytes, initial.peak_bytes.max(retained));
        let asset = make_audio_handle();
        let id = written(|out| {
            // SAFETY: the name is readable for 5 bytes.
            unsafe { acacia_audio_bank_create(b"retry".as_ptr(), 5, out) }
        })
        .unwrap();
        let retry_baseline = usage(-1).reserved_bytes;
        let retry_retained = retained - baseline + retry_baseline;
        assert_eq!(set_limit(-1, retry_retained - 1), StatusCode::Ok);
        assert_eq!(insert(id, asset), StatusCode::PoolFull);
        assert_eq!(usage(-1).reserved_bytes, retry_baseline);
        assert_eq!(usage(samples).rejected_allocations, 0);
        assert_eq!(usage(dsp).rejected_allocations, 2);
        assert_eq!(set_limit(-1, retry_retained), StatusCode::Ok);
        assert_eq!(insert(id, asset), StatusCode::Ok);
        assert_eq!(usage(-1).reserved_bytes, retry_retained);
        assert_eq!(acacia_audio_bank_unload(id), StatusCode::Ok);
        release_asset_handle(asset).unwrap();
        assert_eq!(usage(-1).reserved_bytes, runtime_baseline);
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
        let memory = runtime_memory();
        for category in [5, -2] {
            let (status, value) = kept(sentinel, |out| {
                acacia_audio_memory_usage(memory.0, category, out)
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(value.limit_bytes, 77);
        }
        assert_eq!(
            acacia_audio_memory_usage(memory.0, -1, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(set_limit(5, 0), StatusCode::InvalidArgument);
        for category in -1..=4 {
            assert_eq!(usage(category).limit_bytes, u64::MAX);
            let limit = usage(category).reserved_bytes + 4096;
            assert_eq!(set_limit(category, limit), StatusCode::Ok);
            assert_eq!(usage(category).limit_bytes, limit);
        }
    })
    .expect("no world is bound");
}

#[test]
fn retained_memory_handles_keep_their_runtime_and_work_without_a_world() {
    let (mut world, _) = audio_world();
    let original = world.resource::<AudioState>().memory();
    let (first, second) = enter_world(&mut world, |_| (runtime_memory(), runtime_memory()))
        .expect("no world is bound");
    drop(world);
    let (mut replacement, _) = audio_world();
    enter_world(&mut replacement, |_| {
        let second_handle = second.0;
        std::thread::spawn(move || {
            assert_eq!(
                acacia_audio_set_memory_limit(second_handle, -1, 8192),
                StatusCode::Ok
            );
        })
        .join()
        .unwrap();
        assert_eq!(original.usage(None).limit_bytes, 8192);
        assert_eq!(usage(-1).limit_bytes, u64::MAX);
        let first_handle = first.0;
        drop(first);
        let sentinel = FfiAudioMemoryUsage {
            limit_bytes: 777,
            ..usage(-1)
        };
        let (status, value) = kept(sentinel, |out| {
            acacia_audio_memory_usage(first_handle, -1, out)
        });
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(value.limit_bytes, 777);
        let (status, value) = kept(sentinel, |out| acacia_audio_memory_usage(second.0, -1, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.limit_bytes, 8192);
    })
    .expect("no world is bound");
}

#[test]
fn standalone_handles_are_independent_and_bad_outputs_do_not_publish_handles() {
    assert_eq!(
        acacia_audio_memory_create(Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_memory_from_runtime(Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        kept(777, |out| acacia_audio_memory_from_runtime(out)),
        (StatusCode::InternalError, 777)
    );
    let handle = written(|out| acacia_audio_memory_create(out)).unwrap();
    let standalone = MemoryHandle(handle);
    assert_eq!(
        acacia_audio_set_memory_limit(standalone.0, -1, 4096),
        StatusCode::Ok
    );
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| assert_eq!(usage(-1).limit_bytes, u64::MAX))
        .expect("no world is bound");
    drop(standalone);
    assert_eq!(
        acacia_audio_memory_release(handle),
        StatusCode::InvalidArgument
    );
}
