use super::support::{audio_world, make_audio_handle, runtime_memory};
use acacia_audio_ffi::ffi_types::{FfiAudioBankInfo, FfiAudioSampleMemory};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn memory() -> FfiAudioSampleMemory {
    let mut value = FfiAudioSampleMemory {
        limit_bytes: 0,
        pcm_bytes: 0,
        encoded_bytes: 0,
        peak_bytes: 0,
        rejected_allocations: 0,
    };
    assert_eq!(
        acacia_audio_sample_memory(runtime_memory().0, Out::from(&mut value)),
        StatusCode::Ok
    );
    value
}

fn create(name: &str, id: Out<'_, u64>) -> StatusCode {
    // SAFETY: `name` is readable for its length.
    unsafe { acacia_audio_bank_create(name.as_ptr(), name.len() as i32, id) }
}

fn insert(bank: u64, name: &str, asset: u64) -> StatusCode {
    // SAFETY: `name` is readable for its length.
    unsafe { acacia_audio_bank_insert_asset(bank, name.as_ptr(), name.len() as i32, asset) }
}

fn remove(bank: u64, name: &str) -> StatusCode {
    // SAFETY: `name` is readable for its length.
    unsafe { acacia_audio_bank_remove_asset(bank, name.as_ptr(), name.len() as i32) }
}

fn list(ids: &mut [u64], count: &mut u32) -> StatusCode {
    // SAFETY: `ids` is writable for its length.
    unsafe { acacia_audio_bank_list(ids.as_mut_ptr(), ids.len() as u32, Out::from(count)) }
}

/// The text `read` copies into a 64-byte buffer, cut to the length it returns.
fn text(read: impl FnOnce(*mut u8, i32) -> i32) -> Vec<u8> {
    let mut out = [0; 64];
    let len = read(out.as_mut_ptr(), 64);
    out[..len as usize].to_vec()
}

#[test]
fn bank_leases_validate_before_retaining_and_release_without_the_original_world() {
    let (mut world, _) = audio_world();
    let (id, first, second) = enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut id = 0;
        assert_eq!(create("leased", Out::from(&mut id)), StatusCode::Ok);
        assert_eq!(insert(id, "tone", asset), StatusCode::Ok);
        release_asset_handle(asset).unwrap();
        assert_eq!(
            acacia_audio_bank_retain(id, Out::null()),
            StatusCode::InvalidArgument
        );
        let mut untouched = 777;
        assert_eq!(
            acacia_audio_bank_retain(0, Out::from(&mut untouched)),
            StatusCode::InvalidArgument
        );
        assert_eq!(untouched, 777);
        let (mut first, mut second) = (0, 0);
        assert_eq!(
            acacia_audio_bank_retain(id, Out::from(&mut first)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_bank_retain(id, Out::from(&mut second)),
            StatusCode::Ok
        );
        assert_ne!(first, second);
        assert_eq!(acacia_audio_bank_unload(id), StatusCode::Ok);
        assert_eq!(
            acacia_audio_bank_retain(id, Out::from(&mut untouched)),
            StatusCode::InvalidArgument
        );
        assert_eq!(untouched, 777);
        (id, first, second)
    })
    .expect("no world is bound");
    let retained = {
        let audio = world.get_resource::<acacia_audio::AudioState>().unwrap();
        let banks = audio.banks();
        assert_eq!(
            banks
                .info(acacia_audio::AudioBankId(id))
                .unwrap()
                .residency_leases,
            2
        );
        banks
            .asset::<acacia_audio::AudioClip>(acacia_audio::AudioBankId(id), "tone")
            .unwrap()
            .get()
            .unwrap()
    };
    let acacia_audio::AudioClipData::Buffer(samples) = &retained.data else {
        unreachable!()
    };
    let payload = std::sync::Arc::downgrade(samples);
    drop(retained);
    drop(world);
    assert!(payload.upgrade().is_some());
    assert_eq!(acacia_audio_bank_release_lease(first), StatusCode::Ok);
    assert_eq!(
        acacia_audio_bank_release_lease(first),
        StatusCode::InvalidArgument
    );
    assert!(payload.upgrade().is_some());
    assert_eq!(acacia_audio_bank_release_lease(second), StatusCode::Ok);
    assert!(payload.upgrade().is_none());
    assert_eq!(
        acacia_audio_bank_release_lease(second),
        StatusCode::InvalidArgument
    );
}

#[test]
fn banks_ffi_preserve_clip_ownership_after_unload_and_enforce_budget() {
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut bank = 0;
        assert_eq!(create("music", Out::from(&mut bank)), StatusCode::Ok);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 15),
            StatusCode::Ok
        );
        assert_eq!(insert(bank, "tone", asset), StatusCode::PoolFull);
        assert_eq!(memory().pcm_bytes, 0);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 16),
            StatusCode::Ok
        );
        assert_eq!(insert(bank, "tone", asset), StatusCode::Ok);
        let mut info = FfiAudioBankInfo {
            id: 0,
            asset_count: 0,
            pinned: 0,
            residency_leases: 0,
            unloading: 0,
        };
        assert_eq!(
            acacia_audio_bank_get_info(bank, Out::from(&mut info)),
            StatusCode::Ok
        );
        assert_eq!((info.id, info.asset_count, info.pinned), (bank, 1, 1));
        let name = text(|out, capacity| {
            // SAFETY: `out` is writable for `capacity` bytes.
            unsafe { acacia_audio_bank_get_name(bank, out, capacity) }
        });
        assert_eq!(name, b"music");
        let clips = text(|out, capacity| {
            // SAFETY: `out` is writable for `capacity` bytes.
            unsafe { acacia_audio_bank_get_asset_names(bank, out, capacity) }
        });
        assert_eq!(clips, b"tone");
        let reference = text(|out, capacity| {
            // SAFETY: the name is readable for 4 bytes and `out` is writable
            // for `capacity` bytes.
            unsafe { acacia_audio_bank_asset_reference(bank, b"tone".as_ptr(), 4, out, capacity) }
        });
        assert_eq!(reference, format!("bank:{bank}/tone").as_bytes());
        let mut uuid = [0; 16];
        let mut retained = 0;
        // SAFETY: the name is readable for 4 bytes.
        let status = unsafe {
            acacia_audio_bank_get_asset(
                bank,
                b"tone".as_ptr(),
                4,
                0,
                Out::from(&mut uuid),
                Out::from(&mut retained),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_bank_unload(bank), StatusCode::Ok);
        release_asset_handle(asset).unwrap();
        assert_eq!(memory().pcm_bytes, 16);
        let mut size = 0;
        assert_eq!(
            acacia_audio_clip_sample_bytes(retained, Out::from(&mut size)),
            StatusCode::Ok
        );
        assert_eq!(size, 16);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 0),
            StatusCode::PoolFull
        );
        assert_eq!(memory().limit_bytes, 16);
        release_asset_handle(retained).unwrap();
        assert_eq!(memory().pcm_bytes, 0);
        assert_eq!(
            acacia_audio_bank_get_info(bank, Out::from(&mut info)),
            StatusCode::InvalidArgument
        );
        assert_eq!(info.id, bank);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 0),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
}

#[test]
fn banks_ffi_validate_outputs_before_mutation_and_trim_only_unpinned_ownership() {
    let (mut world, _) = audio_world();
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        assert_eq!(create("x", Out::null()), StatusCode::InvalidArgument);
        let mut count = 123;
        // SAFETY: capacity 0 makes this a count query; nothing is written to `ids`.
        let status =
            unsafe { acacia_audio_bank_list(std::ptr::null_mut(), 0, Out::from(&mut count)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 0);
        let mut a = 0;
        let mut b = 0;
        assert_eq!(create("a", Out::from(&mut a)), StatusCode::Ok);
        assert_eq!(create("b", Out::from(&mut b)), StatusCode::Ok);
        let mut ids = [777; 2];
        assert_eq!(list(&mut ids[..1], &mut count), StatusCode::InvalidArgument);
        assert_eq!((ids, count), ([777; 2], 0));
        assert_eq!(list(&mut ids, &mut count), StatusCode::Ok);
        assert_eq!((ids, count), ([a, b], 2));
        assert_eq!(insert(a, "tone", asset), StatusCode::Ok);
        assert_eq!(
            acacia_audio_bank_set_pinned(a, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_bank_set_pinned(a, 0), StatusCode::Ok);
        assert_eq!(
            acacia_audio_bank_trim(0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(list(&mut ids, &mut count), StatusCode::Ok);
        assert_eq!(count, 2);
        let mut snapshot = memory();
        assert_eq!(
            acacia_audio_bank_trim(0, Out::from(&mut snapshot)),
            StatusCode::Ok
        );
        assert_eq!(snapshot.pcm_bytes, 16);
        assert_eq!(list(&mut ids, &mut count), StatusCode::Ok);
        assert_eq!((ids[0], count), (b, 1));
        assert_eq!(remove(a, "tone"), StatusCode::InvalidArgument);
        release_asset_handle(asset).unwrap();
        assert_eq!(memory().pcm_bytes, 0);
    })
    .expect("no world is bound");
}

#[cfg(feature = "wav")]
#[test]
fn banks_ffi_load_bytes_and_files_validate_options_and_leave_failed_entries_absent() {
    let (mut world, _) = audio_world();
    let bytes = super::support::generate_pcm16_wav_bytes(48_000, 1, 4);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bank.wav");
    std::fs::write(&path, &bytes).unwrap();
    let path = path.to_str().unwrap().as_bytes();
    let load_bytes = |id: u64, codec: u8| {
        // SAFETY: the name and `bytes` are readable for their lengths.
        unsafe {
            acacia_audio_bank_load_bytes(
                id,
                b"bytes".as_ptr(),
                5,
                bytes.as_ptr(),
                bytes.len() as u32,
                codec,
                0,
                4,
            )
        }
    };
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(create("load", Out::from(&mut id)), StatusCode::Ok);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 0),
            StatusCode::Ok
        );
        assert_eq!(load_bytes(id, 0), StatusCode::PoolFull);
        assert_eq!(memory().pcm_bytes, 0);
        assert_eq!(memory().encoded_bytes, 0);
        // SAFETY: the name and `path` are readable for their lengths.
        let status = unsafe {
            acacia_audio_bank_load_file(
                id,
                b"disk".as_ptr(),
                4,
                path.as_ptr(),
                path.len() as i32,
                0,
                1,
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_audio_set_memory_limit(runtime_memory().0, 0, 32_000),
            StatusCode::Ok
        );
        assert_eq!(load_bytes(id, 99), StatusCode::InvalidArgument);
        assert_eq!(load_bytes(id, 0), StatusCode::Ok);
        assert_eq!(memory().pcm_bytes, 16);
        assert_eq!(memory().encoded_bytes, 0);
        assert_eq!(remove(id, "bytes"), StatusCode::Ok);
        assert_eq!(memory().pcm_bytes, 0);
    })
    .expect("no world is bound");
}
