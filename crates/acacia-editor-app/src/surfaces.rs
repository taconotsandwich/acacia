use std::collections::BTreeSet;

use acacia_app::{App, FrameDemand};
use acacia_core::WindowId;
use acacia_ecs::{Phase, Resource, World};
use acacia_editor_host::{
    game_view_metrics::RenderBufferMetrics,
    render_coordinator::tick::EditorSurfaceMetrics,
    session_thread::{AssetPreviewPicture, SessionHandle},
    viewport_contract::{AuthoringOverlay, PublishedSurface},
};
use acacia_editor_ui::surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_ui_paint::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicFramePumps, UIDynamicFrameSink, UIDynamicImageSources,
    UIDynamicSourceFormat, UIDynamicSourceId,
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

struct TextureFrame {
    kind: SurfaceKind,
    frames: acacia_gpu::TextureConsumer,
    #[cfg(feature = "editor-package-acacia-rendering")]
    sampled: Option<(u64, u64)>,
}

/// Where the UI samples the frames of each surface: where the World View that
/// renders it publishes them. An editor that links no World View shows no
/// rendered frames.
#[derive(Clone, Default)]
pub struct SurfaceSources {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub world: acacia_rendering_editor::viewport::PublishedFrames,
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub asset_preview: acacia_rendering_editor::viewport::PublishedFrames,
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub game_view: acacia_rendering_editor::viewport::PublishedFrames,
}

impl SurfaceSources {
    /// The exchange holding the frame shown on `kind`.
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    fn frames(&self, kind: SurfaceKind) -> Option<acacia_gpu::TextureConsumer> {
        match kind {
            SurfaceKind::World => self.world.consumer(),
            SurfaceKind::AssetPreview => self.asset_preview.consumer(),
            SurfaceKind::GameView => self.game_view.consumer(),
            SurfaceKind::WorldOverlay | SurfaceKind::AssetOverlay => None,
        }
    }

    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    fn frames(&self, _: SurfaceKind) -> Option<acacia_gpu::TextureConsumer> {
        None
    }
}

#[derive(Default)]
struct SurfaceFrames {
    sources: SurfaceSources,
    revision: u64,
    images: Vec<ImageFrame>,
    /// The surfaces shown as the frames a renderer publishes, which the UI
    /// samples where it draws them.
    textures: Vec<TextureFrame>,
    active: Vec<(SurfaceKind, UIDynamicSourceId)>,
    /// The surfaces given a new picture since their windows were last asked
    /// for. The UI is told nothing of new pixels in a picture it shows.
    renewed: Vec<SurfaceKind>,
}
impl Resource for SurfaceFrames {}

pub fn install(app: &mut App, sources: SurfaceSources) {
    app.add_resource(SurfaceFrames {
        sources,
        ..SurfaceFrames::default()
    });
    app.world.resource_mut::<UIDynamicFramePumps>().register(pump);
    app.add_exclusive_system(Phase::EarlyUpdate, receive);
    // Hand the session thread what the canvases presented to it raised this
    // frame: after input published it, before editor code there reads it.
    #[cfg(feature = "editor-package-acacia-ui")]
    {
        acacia_editor_ui::managed_windows::install(app);
    }
    app.add_exclusive_system(Phase::LateUpdate, tick);
}

/// Take in what the session thread made since the last frame, before the
/// editor script reads it. The thread asked for this frame when it made it.
fn receive(world: &mut World) {
    let Some(frame) = world.resource::<SessionHandle>().take_frame() else {
        return;
    };
    let mut surfaces = world.resource_mut::<EditorSurfaces>();
    surfaces.viewport_view = (frame.viewport_view.0.index(), frame.viewport_view.1);
    surfaces.viewport_follows_game_camera_effects = frame.viewport_follows_game_camera_effects;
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
    world
        .resource_mut::<acacia_editor_ui::workflow::EditorWorkflow>()
        .is_building = frame.is_building;
    if let Some(prompt) = frame.rebuild_prompt {
        // Actions already queued for this frame wait behind the prompt.
        let mut platform = world.resource_mut::<acacia_editor_ui::platform::EditorPlatform>();
        platform
            .requests
            .push(acacia_editor_ui::platform::PlatformRequest::RebuildBeforePlay(prompt));
        platform.dialog_open = true;
    }
    if !frame.window_close_prompts.is_empty() {
        let mut platform = world.resource_mut::<acacia_editor_ui::platform::EditorPlatform>();
        platform.requests.extend(
            frame
                .window_close_prompts
                .into_iter()
                .map(acacia_editor_ui::platform::PlatformRequest::WindowClose),
        );
        platform.dialog_open = true;
    }
    if !frame.notifications.is_empty() {
        world
            .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
            .notifications
            .extend(frame.notifications);
    }
    if frame.close_requested {
        world
            .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
            .requests
            .push(acacia_editor_ui::platform::PlatformRequest::Document(
                acacia_editor_host::document_workflow::DocumentIntent::Quit,
            ));
    }
    let mut frames = world.resource_mut::<SurfaceFrames>();
    frames.receive(SurfaceKind::World, Some(SurfaceKind::WorldOverlay), frame.world_frame);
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
    // What editor code wrote on the session thread lands before this frame
    // lays out.
    acacia_editor_host::presentation::apply_editor_dom_ops(world, &frame.presentation);
}

/// Measure the surfaces the editor script laid out, tell the session thread
/// when their sizes change, and attach the images there are to them.
fn tick(world: &mut World) {
    let targets = world.resource::<EditorSurfaces>().targets.clone();
    let bindings: Vec<_> = targets
        .into_iter()
        .filter_map(|target| {
            let canvas = world.get_component::<UICanvas>(target.canvas)?;
            let window = canvas.target_window();
            let scale = world
                .get_resource::<Windows>()
                .and_then(|windows| windows.get(window).map(|window| window.scale_factor))
                .unwrap_or(1.0);
            Some((target, UIDynamicSourceId::new(window, target.element), scale))
        })
        .collect();
    world.resource_mut::<EditorSurfaces>().targets = bindings.iter().map(|(target, _, _)| *target).collect();
    let measured = |kind| {
        bindings.iter().find_map(|(target, _, scale)| {
            (target.kind == kind)
                .then(|| RenderBufferMetrics::from_logical(target.width, target.height, *scale as f32))
                .flatten()
        })
    };
    let metrics = EditorSurfaceMetrics {
        world: measured(SurfaceKind::World),
        asset_preview: measured(SurfaceKind::AssetPreview),
        game_view: measured(SurfaceKind::GameView),
    };
    let mut surfaces = world.resource_mut::<EditorSurfaces>();
    if surfaces.metrics != metrics {
        surfaces.metrics = metrics;
        world.resource::<SessionHandle>().set_surface_metrics(metrics);
    }
    let shown = world.resource::<SurfaceFrames>().shown();
    let kinds: Vec<_> = shown.iter().map(|(kind, _)| *kind).collect();
    let active = attach(world, &bindings, &kinds);
    let old = std::mem::replace(&mut world.resource_mut::<SurfaceFrames>().active, active.clone());
    let mut sources = world.resource_mut::<UIDynamicImageSources>();
    for (_, id) in old {
        if !active.iter().any(|(_, live)| *live == id) {
            sources.unregister(id);
        }
    }
    for (kind, id) in active {
        if let Some((_, format)) = shown.iter().find(|(shown, _)| *shown == kind) {
            sources.register(id, *format);
        }
    }
    let windows = world.resource_mut::<SurfaceFrames>().take_renewed_windows();
    let demand = world.resource::<FrameDemand>();
    for window in windows {
        demand.request_window_render(window.value());
    }
}

fn attach(
    world: &mut World,
    bindings: &[(SurfaceTarget, UIDynamicSourceId, f64)],
    images: &[SurfaceKind],
) -> Vec<(SurfaceKind, UIDynamicSourceId)> {
    world
        .resource_scope::<UIDocumentStore, _>(|world, mut store| {
            let mut active = Vec::new();
            for (target, id, _) in bindings {
                let Some(document) = store.get_mut(target.canvas) else {
                    continue;
                };
                let Ok(entity) = document.resolve(world, target.element) else {
                    continue;
                };
                let source = images.contains(&target.kind).then_some(*id);
                document.set_dynamic_image_slot(world, entity, source);
                if let Some(source) = source {
                    active.push((target.kind, source));
                }
            }
            active
        })
        .unwrap_or_default()
}

impl SurfaceFrames {
    /// The windows that show a surface given a new picture since this was
    /// last asked.
    fn take_renewed_windows(&mut self) -> BTreeSet<WindowId> {
        let renewed = std::mem::take(&mut self.renewed);
        let shows_new = self.active.iter().filter(|(kind, _)| renewed.contains(kind));
        shows_new.map(|(_, source)| source.window).collect()
    }

    fn receive(&mut self, kind: SurfaceKind, overlay: Option<SurfaceKind>, surface: Option<PublishedSurface>) {
        let Some(surface) = surface else { return };
        let Some(frames) = self.sources.frames(kind) else {
            return;
        };
        self.show(kind, overlay, surface, frames);
    }

    /// Show `surface` on `kind` as the latest of `frames`.
    fn show(
        &mut self,
        kind: SurfaceKind,
        overlay: Option<SurfaceKind>,
        surface: PublishedSurface,
        frames: acacia_gpu::TextureConsumer,
    ) {
        self.revision += 1;
        self.renewed.push(kind);
        let (width, height) = (surface.width, surface.height);
        self.replace(kind, width, height, None);
        self.textures.push(TextureFrame {
            kind,
            frames,
            #[cfg(feature = "editor-package-acacia-rendering")]
            sampled: None,
        });
        if let Some(kind) = overlay {
            self.overlay(kind, width, height, surface.overlay);
        }
    }

    /// The surfaces there is something to show on, and what each shows.
    fn shown(&self) -> Vec<(SurfaceKind, UIDynamicSourceFormat)> {
        let images = self
            .images
            .iter()
            .map(|image| (image.kind, UIDynamicSourceFormat::Rgba8));
        let textures = self
            .textures
            .iter()
            .map(|texture| (texture.kind, UIDynamicSourceFormat::Texture));
        images.chain(textures).collect()
    }

    /// Show the overlay drawn over a frame, taking it in only when the
    /// renderer painted it anew.
    fn overlay(&mut self, kind: SurfaceKind, width: u32, height: u32, overlay: Option<AuthoringOverlay>) {
        let Some(overlay) = overlay else {
            self.replace(kind, width, height, None);
            return;
        };
        let shown = |image: &ImageFrame| image.kind == kind && image.overlay == Some(overlay.revision);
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
        self.renewed.push(kind);
        let (width, height) = image.dimensions();
        self.replace(kind, width, height, Some(image.as_raw().clone()));
        self.replace(overlay, width, height, None);
    }

    fn replace(&mut self, kind: SurfaceKind, width: u32, height: u32, pixels: Option<Vec<u8>>) {
        self.images.retain(|image| image.kind != kind);
        self.textures.retain(|texture| texture.kind != kind);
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

fn pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let Some(mut frames) = world.resources().borrow_mut::<SurfaceFrames>() else {
        return;
    };
    let SurfaceFrames {
        sources: _,
        revision,
        images,
        textures,
        active,
        renewed: _,
    } = &mut *frames;
    for (kind, source) in active.iter() {
        if let Some(published) = textures.iter_mut().find(|texture| texture.kind == *kind) {
            offer_latest(sink, *source, published, revision);
            continue;
        }
        let Some(image) = images.iter().find(|image| image.kind == *kind) else {
            continue;
        };
        submit(
            sink,
            *source,
            UIDynamicFrame {
                width: image.width,
                height: image.height,
                revision: image.revision,
                payload: UIDynamicFramePayload::Rgba8(&image.pixels),
            },
        );
    }
}

/// Hand the UI the frame a renderer published last, every UI frame: paint
/// binds it again only when it is a newer one.
#[cfg(feature = "editor-package-acacia-rendering")]
fn offer_latest(
    sink: &mut UIDynamicFrameSink<'_>,
    source: UIDynamicSourceId,
    texture: &mut TextureFrame,
    revision: &mut u64,
) {
    let Some(frame) = texture.frames.latest() else {
        return;
    };
    // Generations belong to an exchange. A replacement exchange can restart
    // at the generation already bound to this UI source.
    if texture
        .sampled
        .is_none_or(|(generation, _)| generation != frame.generation)
    {
        *revision += 1;
        texture.sampled = Some((frame.generation, *revision));
    }
    let (_, revision) = texture.sampled.unwrap();
    submit(
        sink,
        source,
        UIDynamicFrame {
            width: frame.width,
            height: frame.height,
            revision,
            payload: UIDynamicFramePayload::Texture(acacia_ui_paint::UIDynamicTextureFrame {
                frame: &frame,
                consumer: &texture.frames,
            }),
        },
    );
}

#[cfg(not(feature = "editor-package-acacia-rendering"))]
fn offer_latest(_: &mut UIDynamicFrameSink<'_>, _: UIDynamicSourceId, texture: &mut TextureFrame, _: &mut u64) {
    match texture.frames {}
}

fn submit(sink: &mut UIDynamicFrameSink<'_>, source: UIDynamicSourceId, frame: UIDynamicFrame<'_>) {
    if let Err(error) = sink.submit(source, frame) {
        tracing::error!(%error, "editor surface upload failed");
    }
}

#[cfg(test)]
#[path = "tests/surfaces/mod.rs"]
mod tests;
