use acacia_app::App;
use acacia_ecs::{Phase, Resource, World};
use acacia_editor_host::{
    game_view_metrics::RenderBufferMetrics,
    render_coordinator::{readback::ViewportReadbackFrame, tick::EditorSurfaceMetrics},
    session_thread::{AssetPreviewPicture, SessionHandle},
    viewport_contract::AuthoringOverlay,
};
use acacia_editor_ui::surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use acacia_ui::{UICanvas, UiDocumentStore};
use acacia_ui_paint::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFramePumps, UiDynamicFrameSink,
    UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId,
};
use acacia_window::Windows;

struct ImageFrame {
    kind: SurfaceKind,
    width: u32,
    height: u32,
    revision: u64,
    /// The renderer's revision of the overlay these pixels show.
    overlay: Option<u64>,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct SurfaceFrames {
    revision: u64,
    images: Vec<ImageFrame>,
    active: Vec<(SurfaceKind, UiDynamicSourceId)>,
}
impl Resource for SurfaceFrames {}

pub fn install(app: &mut App) {
    app.add_resource(SurfaceFrames::default());
    app.world
        .resource_mut::<UiDynamicFramePumps>()
        .register(pump);
    app.add_exclusive_system(Phase::EarlyUpdate, receive);
    app.add_exclusive_system(Phase::LateUpdate, tick);
}

/// Take in what the session thread made since the last frame, before the
/// editor script reads it. The thread asked for this frame when it made it.
fn receive(world: &mut World) {
    let Some(frame) = world.resource::<SessionHandle>().take_frame() else {
        return;
    };
    let surfaces = world.resource_mut::<EditorSurfaces>();
    surfaces.viewport_view = (frame.viewport_view.0.index(), frame.viewport_view.1);
    if let Some(status) = frame.game_view_camera_status {
        surfaces.camera_status = status;
    }
    world
        .resource_mut::<acacia_editor_ui::authoring::EditorAuthoring>()
        .declarations = frame.declarations;
    if let Some(profiler) = frame.profiler {
        world
            .resource_mut::<acacia_editor_ui::profiler::EditorProfiler>()
            .receive(profiler);
    }
    let workflow = world.resource_mut::<acacia_editor_ui::workflow::EditorWorkflow>();
    workflow.is_building = frame.is_building;
    if let Some(prompt) = frame.rebuild_prompt {
        workflow.rebuild = Some((prompt.title.to_owned(), prompt.reason));
    }
    let frames = world.resource_mut::<SurfaceFrames>();
    frames.receive(
        SurfaceKind::World,
        Some(SurfaceKind::WorldOverlay),
        frame.world_frame,
    );
    match frame.asset_preview {
        Some(AssetPreviewPicture::Rendered(picture)) => frames.receive(
            SurfaceKind::AssetPreview,
            Some(SurfaceKind::AssetOverlay),
            Some(picture),
        ),
        Some(AssetPreviewPicture::Image(image)) => {
            frames.still(SurfaceKind::AssetPreview, SurfaceKind::AssetOverlay, &image)
        }
        None => {}
    }
    frames.receive(SurfaceKind::GameView, None, frame.game_view_frame);
}

/// Measure the surfaces the editor script laid out, tell the session thread
/// when their sizes change, and attach the images there are to them.
fn tick(world: &mut World) {
    let targets = world.resource::<EditorSurfaces>().targets.clone();
    let bindings: Vec<_> = targets
        .into_iter()
        .filter_map(|target| {
            let canvas = world.get_component::<UICanvas>(target.canvas)?;
            let window = canvas.target_window;
            let scale = world
                .get_resource::<Windows>()
                .and_then(|windows| windows.get(window).map(|window| window.scale_factor))
                .unwrap_or(1.0);
            Some((
                target,
                UiDynamicSourceId::new(window, target.element),
                scale,
            ))
        })
        .collect();
    world.resource_mut::<EditorSurfaces>().targets =
        bindings.iter().map(|(target, _, _)| *target).collect();
    let measured = |kind| {
        bindings.iter().find_map(|(target, _, scale)| {
            (target.kind == kind)
                .then(|| {
                    RenderBufferMetrics::from_logical(target.width, target.height, *scale as f32)
                })
                .flatten()
        })
    };
    let metrics = EditorSurfaceMetrics {
        world: measured(SurfaceKind::World),
        asset_preview: measured(SurfaceKind::AssetPreview),
        game_view: measured(SurfaceKind::GameView),
    };
    let surfaces = world.resource_mut::<EditorSurfaces>();
    if surfaces.metrics != metrics {
        surfaces.metrics = metrics;
        world
            .resource::<SessionHandle>()
            .set_surface_metrics(metrics);
    }
    let kinds: Vec<_> = world
        .resource::<SurfaceFrames>()
        .images
        .iter()
        .map(|image| image.kind)
        .collect();
    let active = attach(world.resource_mut::<UiDocumentStore>(), &bindings, &kinds);
    let old = std::mem::replace(
        &mut world.resource_mut::<SurfaceFrames>().active,
        active.clone(),
    );
    let sources = world.resource_mut::<UiDynamicImageSources>();
    for (_, id) in old {
        if !active.iter().any(|(_, live)| *live == id) {
            sources.unregister(id);
        }
    }
    for (_, id) in active {
        sources.register(id, UiDynamicSourceFormat::Rgba8);
    }
}

fn attach(
    store: &mut UiDocumentStore,
    bindings: &[(SurfaceTarget, UiDynamicSourceId, f64)],
    images: &[SurfaceKind],
) -> Vec<(SurfaceKind, UiDynamicSourceId)> {
    let mut active = Vec::new();
    for (target, id, _) in bindings {
        let Some(document) = store.get_mut(target.canvas) else {
            continue;
        };
        let Ok(node) = document.resolve(target.element) else {
            continue;
        };
        let source = images.contains(&target.kind).then_some(*id);
        document.set_dynamic_image_at(node, source);
        if let Some(source) = source {
            active.push((target.kind, source));
        }
    }
    active
}

impl SurfaceFrames {
    fn receive(
        &mut self,
        kind: SurfaceKind,
        overlay: Option<SurfaceKind>,
        frame: Option<ViewportReadbackFrame>,
    ) {
        let Some(frame) = frame else { return };
        self.revision += 1;
        let width = frame.surface.width;
        let height = frame.surface.height;
        self.replace(kind, width, height, Some(frame.pixels));
        if let Some(kind) = overlay {
            self.overlay(kind, width, height, frame.overlay);
        }
    }

    /// Show the overlay drawn over a frame, taking it in only when the
    /// renderer painted it anew.
    fn overlay(
        &mut self,
        kind: SurfaceKind,
        width: u32,
        height: u32,
        overlay: Option<AuthoringOverlay>,
    ) {
        let Some(overlay) = overlay else {
            self.replace(kind, width, height, None);
            return;
        };
        let shown =
            |image: &ImageFrame| image.kind == kind && image.overlay == Some(overlay.revision);
        if self.images.iter().any(shown) {
            return;
        }
        self.images.retain(|image| image.kind != kind);
        self.images.push(ImageFrame {
            kind,
            width,
            height,
            revision: self.revision,
            overlay: Some(overlay.revision),
            pixels: straight_alpha(overlay.pixels.to_vec()),
        });
    }

    /// Show an image as it is, with nothing drawn over it.
    fn still(&mut self, kind: SurfaceKind, overlay: SurfaceKind, image: &image::RgbaImage) {
        self.revision += 1;
        let (width, height) = image.dimensions();
        self.replace(kind, width, height, Some(image.as_raw().clone()));
        self.replace(overlay, width, height, None);
    }

    fn replace(&mut self, kind: SurfaceKind, width: u32, height: u32, pixels: Option<Vec<u8>>) {
        self.images.retain(|image| image.kind != kind);
        if let Some(pixels) = pixels {
            self.images.push(ImageFrame {
                kind,
                width,
                height,
                revision: self.revision,
                overlay: None,
                pixels,
            });
        }
    }
}

/// The renderer draws its overlay premultiplied, as Slint shows it; an
/// image source takes straight alpha.
fn straight_alpha(mut pixels: Vec<u8>) -> Vec<u8> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let straight = (u32::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = u8::try_from(straight).unwrap_or(u8::MAX);
        }
    }
    pixels
}

fn pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    let frames = world.resource::<SurfaceFrames>();
    for (kind, source) in &frames.active {
        let Some(image) = frames.images.iter().find(|image| image.kind == *kind) else {
            continue;
        };
        if sink.uploaded_revision(*source) == Some(image.revision) {
            continue;
        }
        if let Err(error) = sink.submit(
            *source,
            UiDynamicFrame {
                width: image.width,
                height: image.height,
                revision: image.revision,
                payload: UiDynamicFramePayload::Rgba8(&image.pixels),
            },
        ) {
            tracing::error!(%error, "editor surface upload failed");
        }
    }
}

#[cfg(test)]
#[path = "tests/surfaces/mod.rs"]
mod tests;
