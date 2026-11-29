//! The fog builds its pipelines once and draws every later frame with them.
//!
//! The post pipeline build counter is shared by the whole process, so a
//! test beside this one building any post pipeline would move it: the test
//! is ignored and `just verify gpu-volumetric-fog-builds` runs it alone.

use std::sync::atomic::Ordering;

use acacia_post::pipeline_cache::BUILD_COUNT;

use super::{SUNLIT_SCENE, assert_sunlit, fog_app, run_frame, shader_library};

/// The pipelines the fog draws an unclustered frame with: scatter,
/// integrate and apply.
const FOG_PIPELINES: u64 = 3;

#[test]
#[ignore = "counts the process-wide post pipeline builds; just verify gpu-volumetric-fog-builds runs it alone"]
fn fog_builds_its_pipelines_on_the_first_frame_only() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let (mut app, pixels) = fog_app(&gpu, &shaders, 1, SUNLIT_SCENE, super::fog());
    let builds = || BUILD_COUNT.load(Ordering::Relaxed);

    let before = builds();
    assert_sunlit(&run_frame(&gpu, &mut app, &pixels), "on frame 1");
    let first = builds() - before;
    assert_eq!(
        first, FOG_PIPELINES,
        "the first fog frame builds {first} post pipelines, not its scatter, integrate \
         and apply pipelines"
    );
    for frame in 2..=4 {
        let shown = run_frame(&gpu, &mut app, &pixels);
        assert_eq!(
            builds() - before,
            first,
            "frame {frame} builds a fog pipeline again"
        );
        assert_sunlit(&shown, &format!("on frame {frame}"));
    }
}
