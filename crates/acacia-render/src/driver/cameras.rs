//! The cameras a frame renders: every registered kind's, merged by priority.

use super::*;

/// The cameras of one [`CameraSourceKind`] and how each renders, registered
/// through [`CameraRenderers::register_kind_cameras`].
#[derive(Clone, Copy, Debug)]
pub struct KindCameras {
    cameras: fn(&World) -> Vec<(i32, RenderOutputDescriptor)>,
    render: fn(&mut World, &mut RenderFrame<'_>, RenderOutputDescriptor),
}

impl KindCameras {
    /// `cameras` gives the kind's cameras that render this frame, each with
    /// its priority and output, in render order with priorities that never
    /// decrease. `render` renders one of those outputs.
    pub fn new(
        cameras: fn(&World) -> Vec<(i32, RenderOutputDescriptor)>,
        render: fn(&mut World, &mut RenderFrame<'_>, RenderOutputDescriptor),
    ) -> Self {
        Self { cameras, render }
    }
}

/// One output of a frame, and the kind's render that renders it; the
/// default output has none.
pub(crate) struct FrameCamera {
    pub(crate) output: RenderOutputDescriptor,
    pub(crate) render: Option<fn(&mut World, &mut RenderFrame<'_>, RenderOutputDescriptor)>,
}

/// Every output the frame renders, in order.
///
/// The first registered kind is the frame's base kind. When it has no
/// camera, or no kind is registered, the default output renders first. The
/// kinds' cameras then render merged by priority; at equal priority the
/// earlier kind renders first. Only a base kind's camera is the main camera.
pub(crate) fn plan(world: &World) -> Vec<FrameCamera> {
    let kinds = world
        .get_resource::<CameraRenderers>()
        .map(|renderers| renderers.registered_kind_cameras())
        .unwrap_or_default();
    let mut queues: Vec<_> = kinds
        .into_iter()
        .map(|cameras| ((cameras.cameras)(world).into_iter().peekable(), cameras.render))
        .collect();
    let mut frame = Vec::new();
    if queues.first_mut().is_none_or(|(queue, _)| queue.peek().is_none()) {
        frame.push(FrameCamera {
            output: RenderOutputDescriptor::default(),
            render: None,
        });
    }
    loop {
        let next = queues
            .iter_mut()
            .enumerate()
            .filter_map(|(index, (queue, _))| queue.peek().map(|(priority, _)| (*priority, index)))
            .min();
        let Some((_, index)) = next else {
            break;
        };
        let (queue, render) = &mut queues[index];
        if let Some((_, output)) = queue.next() {
            frame.push(FrameCamera {
                output: if index == 0 {
                    output
                } else {
                    output.with_is_main_camera(false)
                },
                render: Some(*render),
            });
        }
    }
    frame
}

/// Whether a frame of `world` draws more than the default output: a camera
/// renders, or a custom pipeline draws what it likes.
pub fn draws_scene(world: &World) -> bool {
    world.resources().contains::<RenderPipelineHost>() || plan(world).iter().any(|camera| camera.render.is_some())
}

/// Plan the frame's cameras, then run every frame preparer for their
/// outputs.
pub(crate) fn prepare_frame(world: &mut World) -> Result<Vec<FrameCamera>, Box<dyn std::error::Error + Send + Sync>> {
    acacia_zone::engine::prepare_zones(world);
    let cameras = plan(world);
    let outputs: Vec<_> = cameras
        .iter()
        .map(|camera| {
            let resolved = super::resolved_renderer_id(world, camera.output.renderer, camera.output.kind);
            camera.output.clone().with_renderer(resolved)
        })
        .collect();
    let preparers = world
        .get_resource::<RenderOutputPreparers>()
        .map(|preparers| preparers.frames.clone())
        .unwrap_or_default();
    for prepare in preparers {
        prepare(world, &outputs)?;
    }
    Ok(cameras)
}
