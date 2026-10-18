//! The camera a session draws with, described for the Game View's status line.

use acacia_ecs::World;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
use acacia_ecs::{Active, IncludeInactive};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_render3d::{Camera3D, Projection};

/// The camera the game draws its `width` by `height` frames with, by the
/// runtime's own selection rules.
pub(super) fn describe(world: &World, width: u32, height: u32) -> String {
    let output = format!(
        "{width}x{height} ({:.2}:1)",
        width as f32 / height.max(1) as f32
    );
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        let mut cameras = Vec::new();
        world.for_each_instance::<acacia_render2d::Camera2D>(Active, |entity, camera| {
            cameras.push((entity, *camera, ()));
        });
        if let Some((entity, camera, ())) = acacia_render2d::select_active_camera2d(cameras) {
            let position = world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| transform.position)
                .or_else(|| {
                    world
                        .get_component::<LocalTransform2D>(entity)
                        .map(|transform| transform.position)
                })
                .unwrap_or_default();
            return format!(
                "Camera2D | pos ({:.2}, {:.2}) | priority {} | zoom {:.2} | output {output}",
                position.x, position.y, camera.priority, camera.zoom
            );
        }
    }
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        let mut cameras = Vec::new();
        world.for_each_instance::<Camera3D>(Active, |entity, camera| {
            cameras.push((entity, camera.clone(), ()));
        });
        if let Some((_, camera, ())) = acacia_render3d::select_main_camera3d(cameras) {
            let rect = camera.viewport.pixel_rect(width, height);
            return format!(
                "Camera3D | priority {} | {} | viewport {}x{} | output {output}",
                camera.priority,
                projection(&camera.projection),
                rect.width,
                rect.height
            );
        }
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    let camera2d_count = count::<acacia_render2d::Camera2D>(world);
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    let camera2d_count = 0;
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let camera3d_count = count::<Camera3D>(world);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let camera3d_count = 0;
    #[cfg(not(any(
        feature = "editor-package-acacia-rendering2d",
        feature = "editor-package-acacia-rendering3d"
    )))]
    let _ = world;
    format!(
        "No enabled runtime camera | Camera2D {camera2d_count} | Camera3D {camera3d_count} | output {output}"
    )
}

#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
fn count<T: 'static>(world: &World) -> usize {
    let mut count = 0;
    world.for_each_instance::<T>(IncludeInactive, |_, _| count += 1);
    count
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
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
