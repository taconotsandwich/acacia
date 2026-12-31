use super::*;

/// A map projected onto a target LOD, validated when projected.
pub(super) struct RetargetLodBinding {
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
        let tracks = self.clip.resolve_tracks(self.server, time, &mut scratch.streams)?;
        let time = self.clip.wrap_time(time);
        if let Some((map, source)) = &self.retarget {
            let cached = scratch
                .lod_bindings
                .binding(map, source, target, || {
                    let (source_lod, projected) = map.project_lod(source, target)?;
                    Ok(RetargetLodBinding { source_lod, projected })
                })
                .as_ref()
                .map_err(Clone::clone)?;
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
                .sample_near(time, source, &mut pose, &mut scratch.segments, |bone| {
                    cached.source_lod.index(bone)
                });
            let result =
                cached
                    .projected
                    .bind_validated(source, target.skeleton())
                    .apply(&pose, output, &mut scratch.retarget);
            scratch.source_pose = pose.transforms;
            result?;
        } else {
            output.transforms.clone_from(&target.skeleton().rest_pose);
            tracks
                .tracks()
                .sample_near(time, target.skeleton(), output, &mut scratch.segments, |bone| {
                    target.index(bone)
                });
        }
        Ok(())
    }
}
