use super::*;
use crate::clip_source::{AnimationClipSource, ClipSamplingScratch};
use crate::pose::PoseBuffer;

#[test]
fn compressed_segments_sample_only_retained_bones_at_boundaries_and_reverse_times() {
    let skeleton = skeleton();
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    let source = clip(id, 0.4).compressed(&Default::default()).unwrap();
    let owner = AssetId::new();
    let segmented = source.segmented(owner, "", 0.4).unwrap();
    for segment in &segmented.segments {
        crate::test_assets::add_asset_catalog(
            &mut server,
            &[(
                &format!("project://assets/{}.acaciadata", segment.id),
                segment.id,
                "acacia.animation3d.clipsegment",
            )],
        );
        let handle = server.load_from_bytes::<crate::clip::streaming::ClipSegment>(segment.id, &segment.bytes);
        assert!(
            handle.get().is_some(),
            "{:?}",
            acacia_loader::engine::handle_error(&handle)
        );
    }
    let clip = crate::test_assets::load(&mut server, owner, &segmented.clip);
    let loaded = AnimationClipSource::from(clip.id()).resolve(&server, id).unwrap();
    let lod = Arc::new(SkeletonLod::compile(&skeleton, [3]).unwrap());
    let mut scratch = ClipSamplingScratch::default();
    for time in [0.0, 0.4, 0.8, 1.999, 2.0, -0.1, 0.3, -4.0] {
        scratch.streams.begin_frame();
        let mut output = PoseBuffer::new(3);
        loaded.sample_lod(&lod, time, &mut output, &mut scratch).unwrap();
        scratch.streams.finish_frame();
        let mut reference = PoseBuffer::from_rest_pose(&skeleton);
        source.sample(time, &skeleton, &mut reference).unwrap();
        for (&bone, transform) in lod.bones().iter().zip(output.transforms) {
            assert_eq!(transform, reference.transforms[bone as usize]);
        }
        assert_eq!(scratch.streams.active_requests(), 1);
    }
}
