use acacia_audio::ffi::*;
use acacia_audio::{GraphPin, SourceGraphDefinition, SourceGraphNodeKind};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::{loaded_asset, release_asset_handle};
use acacia_scripting_core::{FfiAudioGraphClip, StatusCode};

#[test]
fn graph_ffi_validates_assets_and_does_not_partially_write_on_failure() {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            45,
            SourceGraphNodeKind::Clip {
                clip: "clip".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(45, "audio"));
    let bytes = graph.to_runtime_bytes().unwrap();
    let expected = acacia_binary::binary_value::encode(
        &acacia_binary::to_value(graph.validate().unwrap()).unwrap(),
    )
    .unwrap();
    let mut order = vec![99; expected.len() + 1];
    let (mut id, mut clip, mut handle) = ([0; 16], 0, 0);
    // SAFETY: every graph, binding, key and output pointer comes from a live
    // buffer of the length passed with it; the null pointers paired with
    // nonzero lengths are the rejections under test.
    unsafe {
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                0,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                0
            ),
            expected.len() as i32
        );
        assert!(order.iter().all(|&byte| byte == 99));
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        assert!(order.iter().all(|&byte| byte == 99));
        assert_eq!(
            acacia_audio_clip_generated(
                0,
                440.0,
                0.01,
                48_000,
                Out::from(&mut id),
                Out::from(&mut clip)
            ),
            StatusCode::Ok
        );
        let binding = FfiAudioGraphClip {
            key: b"clip".as_ptr(),
            key_length: 4,
            handle: clip,
        };
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                &binding,
                1,
                order.as_mut_ptr(),
                order.len() as u32
            ),
            expected.len() as i32
        );
        assert_eq!(&order[..expected.len()], expected);
        assert_eq!(order[expected.len()], 99);
        assert_eq!(
            acacia_audio_source_graph_create(
                bytes.as_ptr(),
                bytes.len() as u32,
                Out::from(&mut id),
                Out::from(&mut handle)
            ),
            StatusCode::Ok
        );
        assert_eq!(
            *loaded_asset::<SourceGraphDefinition>(handle).unwrap(),
            graph
        );
        let count = acacia_audio_source_graph_read(handle, std::ptr::null_mut(), 0);
        assert_eq!(count, bytes.len() as i32);
        let mut read = vec![0; count as usize];
        assert_eq!(
            acacia_audio_source_graph_read(handle, read.as_mut_ptr(), count as u32),
            count
        );
        assert_eq!(
            SourceGraphDefinition::from_runtime_bytes(&read).unwrap(),
            graph
        );
        assert_eq!(
            acacia_audio_source_graph_read(clip, read.as_mut_ptr(), count as u32),
            -1
        );
        assert_eq!(
            acacia_audio_source_graph_validate(
                std::ptr::null(),
                1,
                0,
                std::ptr::null(),
                0,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                std::ptr::null(),
                1,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
        let duplicates = [binding, binding];
        assert_eq!(
            acacia_audio_source_graph_validate(
                bytes.as_ptr(),
                bytes.len() as u32,
                48_000,
                duplicates.as_ptr(),
                2,
                order.as_mut_ptr(),
                2
            ),
            -1
        );
    }
    release_asset_handle(clip).unwrap();
    release_asset_handle(handle).unwrap();
    // SAFETY: a null output with zero capacity is a size query.
    unsafe {
        assert_eq!(
            acacia_audio_source_graph_read(handle, std::ptr::null_mut(), 0),
            -1
        );
    }
}
