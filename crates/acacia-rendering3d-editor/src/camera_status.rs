//! The 3D cameras a session draws with, described for the Game View's status
//! line.

use acacia_ecs::{Active, World};
use acacia_editor_runtime::camera_status::{CAMERA_DESCRIBERS, CameraDescriber, count};
use acacia_render3d::{Camera3D, Projection};

#[linkme::distributed_slice(CAMERA_DESCRIBERS)]
static CAMERA3D: CameraDescriber = CameraDescriber {
    package: "acacia-rendering3d",
    order: 20,
    camera: "Camera3D",
    describe,
    count: count::<Camera3D>,
};

fn describe(world: &World, width: u32, height: u32) -> Option<String> {
    let mut cameras = Vec::new();
    world.for_each_instance::<Camera3D>(Active, |entity, camera| {
        cameras.push((entity, camera.clone(), ()));
    });
    let (_, camera, ()) = acacia_render3d::select_main_camera3d(cameras)?;
    let rect = camera.viewport.pixel_rect(width, height);
    Some(format!(
        "Camera3D | priority {} | {} | viewport {}x{}",
        camera.priority,
        projection(&camera.projection),
        rect.width,
        rect.height
    ))
}

fn projection(projection: &Projection) -> String {
    match projection {
        Projection::Perspective {
            fov_y,
            aspect,
            near,
            far,
        } => format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            fov_y.to_degrees(),
            aspect,
            near,
            far
        ),
        Projection::Orthographic {
            left,
            right,
            bottom,
            top,
            near,
            far,
        } => format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            right - left,
            top - bottom,
            near,
            far
        ),
    }
}
