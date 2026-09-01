use super::*;

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let _ = upload_camera_uniforms_for_job(world, job);
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
    let _ = flush_camera_uploads_for_job(world);
}
