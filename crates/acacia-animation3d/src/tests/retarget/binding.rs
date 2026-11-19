use super::*;
use crate::clip::AnimationClip3D;
use crate::clip_source::{ClipSampleError, ClipSamplingScratch, LoadedClipSource};
use crate::pose::PoseBuffer;
use crate::skeleton::SkeletonLod;
use std::sync::Arc;

#[test]
fn samples_validate_each_map_and_skeleton_identity_once() {
    let source = Arc::new(skeleton());
    let target = Arc::new(skeleton());
    let descriptor = descriptor();
    let map = Arc::new(descriptor.compile(&source, &target).unwrap());
    let loaded = LoadedClipSource::from_assets(
        Arc::new(AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0)),
        descriptor.target_skeleton,
        Some((map, source)),
    )
    .unwrap();
    let mut scratch = ClipSamplingScratch::default();
    let mut output = PoseBuffer::new(0);
    let mut sample = |target: &Arc<Skeleton>| {
        hashes_during(|| {
            loaded
                .sample(target, 0.5, &mut output, &mut scratch)
                .unwrap()
        })
    };
    // Both skeletons on first use, then nothing for the same identities.
    assert_eq!(
        [sample(&target), sample(&target), sample(&target)],
        [2, 0, 0]
    );
    // A reloaded target with the same content is a new identity.
    let reloaded = Arc::new((*target).clone());
    assert_eq!(
        [sample(&reloaded), sample(&reloaded), sample(&target)],
        [2, 0, 0]
    );
    // A failed validation is remembered too.
    let mut changed = (*target).clone();
    changed.rest_pose[1].translation.y = 4.0;
    let changed = Arc::new(changed);
    let mut fail = || {
        hashes_during(|| {
            assert!(matches!(
                loaded.sample(&changed, 0.5, &mut output, &mut scratch),
                Err(ClipSampleError::Retarget(RetargetError::SkeletonChanged {
                    side: SkeletonSide::Target
                }))
            ))
        })
    };
    assert_eq!([fail(), fail()], [2, 0]);
    // A bone LOD validates both full skeletons and signs both projected ones,
    // once per LOD identity.
    let lod = Arc::new(SkeletonLod::compile(&target, [1]).unwrap());
    let mut sample_lod = || {
        hashes_during(|| {
            loaded
                .sample_lod(&lod, 0.5, &mut output, &mut scratch)
                .unwrap()
        })
    };
    assert_eq!([sample_lod(), sample_lod(), sample_lod()], [4, 0, 0]);
}
