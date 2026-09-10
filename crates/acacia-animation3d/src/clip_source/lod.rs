use super::*;
use crate::skeleton::SkeletonLod;

pub(super) struct RetargetLodSampling {
    map: Arc<RetargetMap>,
    source: Arc<Skeleton>,
    target: Arc<SkeletonLod>,
    source_lod: SkeletonLod,
    projected: RetargetMap,
}

impl LoadedClipSource<'_> {
    /// Sample only bones retained by this layout, including the source ancestors
    /// required by retargeting. Uses the same curve decoder and retarget solver.
    pub fn sample_lod(
        &self,
        target: &Arc<SkeletonLod>,
        time: f32,
        output: &mut PoseBuffer,
        scratch: &mut ClipSamplingScratch,
    ) -> Result<(), ClipSampleError> {
        let tracks = self
            .clip
            .resolve_tracks(self.server, time, &mut scratch.streams)?;
        let time = self.clip.wrap_time(time);
        if let Some((map, source)) = &self.retarget {
            let matches = scratch.lod_retarget.as_ref().is_some_and(|cached| {
                Arc::ptr_eq(map, &cached.map)
                    && Arc::ptr_eq(source, &cached.source)
                    && Arc::ptr_eq(target, &cached.target)
            });
            if !matches {
                let (source_lod, projected) = map.project_lod(source, target)?;
                scratch.lod_retarget = Some(RetargetLodSampling {
                    map: map.clone(),
                    source: source.clone(),
                    target: target.clone(),
                    source_lod,
                    projected,
                });
            }
            let cached = scratch.lod_retarget.as_ref().unwrap();
            if cached.projected.bindings().is_empty() {
                output.transforms.clone_from(&target.skeleton().rest_pose);
                return Ok(());
            }
            let source = cached.source_lod.skeleton();
            scratch.source_pose.clone_from(&source.rest_pose);
            let mut pose = PoseBuffer {
                transforms: std::mem::take(&mut scratch.source_pose),
            };
            tracks
                .tracks()
                .sample_mapped(time, source, &mut pose, |bone| {
                    cached.source_lod.index(bone)
                });
            let result = cached.projected.bind(source, target.skeleton())?.apply(
                &pose,
                output,
                &mut scratch.retarget,
            );
            scratch.source_pose = pose.transforms;
            result?;
        } else {
            output.transforms.clone_from(&target.skeleton().rest_pose);
            tracks
                .tracks()
                .sample_mapped(time, target.skeleton(), output, |bone| target.index(bone));
        }
        Ok(())
    }
}
