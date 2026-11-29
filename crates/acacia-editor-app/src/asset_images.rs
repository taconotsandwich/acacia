use std::sync::Arc;

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, Resource, World};
use acacia_editor_host::session_thread::{SessionHandle, WantedThumbnails};
use acacia_editor_ui::thumbnails::{EditorThumbnails, ThumbnailTarget};
use acacia_ui_mount::{UICanvas, UiDocumentStore};
use acacia_ui_paint::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFramePumps, UiDynamicFrameSink,
    UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId,
};

#[cfg(test)]
#[path = "tests/asset_images/mod.rs"]
mod tests;

struct ThumbnailFrame {
    target: ThumbnailTarget,
    source: UiDynamicSourceId,
    image: Arc<image::RgbaImage>,
    revision: u64,
}

#[derive(Default)]
struct ThumbnailFrames {
    revision: u64,
    active: Vec<ThumbnailFrame>,
}
impl Resource for ThumbnailFrames {}

pub fn install(app: &mut App) {
    app.add_resource(ThumbnailFrames::default());
    app.world
        .resource_mut::<UiDynamicFramePumps>()
        .register(pump);
    app.add_exclusive_system(Phase::LateUpdate, tick);
}

fn tick(world: &mut World) {
    let targets: Vec<_> = world
        .resource::<EditorThumbnails>()
        .targets
        .iter()
        .filter_map(|target| {
            let canvas = world.get_component::<UICanvas>(target.canvas)?;
            let store = world.resource::<UiDocumentStore>();
            let document = store.get(target.canvas)?;
            document.resolve(target.image).ok()?;
            document.resolve(target.container).ok()?;
            Some((
                target.clone(),
                UiDynamicSourceId::new(canvas.target_window, target.image),
            ))
        })
        .collect();
    world.resource_mut::<EditorThumbnails>().targets =
        targets.iter().map(|(target, _)| target.clone()).collect();
    let mut wanted = WantedThumbnails::new();
    for (target, _) in &targets {
        wanted
            .entry(target.project.clone())
            .or_default()
            .insert(target.asset.clone());
    }
    // The session makes the thumbnails on its own thread and wakes the frame
    // that can show them; a tile keeps the image it has until then.
    let images = world.resource::<SessionHandle>().thumbnails(&wanted);
    let mut frames = world.remove_resource::<ThumbnailFrames>().unwrap();
    let old = std::mem::take(&mut frames.active);
    for (target, source) in targets {
        let Some(image) = images
            .get(&(target.project.clone(), target.asset.clone()))
            .cloned()
        else {
            continue;
        };
        let revision = old
            .iter()
            .find(|frame| frame.source == source && Arc::ptr_eq(&frame.image, &image))
            .map(|frame| frame.revision)
            .unwrap_or_else(|| {
                frames.revision += 1;
                frames.revision
            });
        frames.active.push(ThumbnailFrame {
            target,
            source,
            image,
            revision,
        });
    }
    // A thumbnail shows on the frame after the one that attached it, and
    // nothing else asks for that frame.
    let shown = |frame: &ThumbnailFrame, others: &[ThumbnailFrame]| {
        others
            .iter()
            .any(|other| other.source == frame.source && other.revision == frame.revision)
    };
    if frames.active.iter().any(|frame| !shown(frame, &old))
        || old.iter().any(|frame| !shown(frame, &frames.active))
    {
        world.resource::<FrameDemand>().request_frame();
    }
    for frame in &old {
        if !frames.active.iter().any(|live| live.source == frame.source) {
            attach(world.resource_mut::<UiDocumentStore>(), frame, false);
            world
                .resource_mut::<UiDynamicImageSources>()
                .unregister(frame.source);
        }
    }
    for frame in &frames.active {
        attach(world.resource_mut::<UiDocumentStore>(), frame, true);
        world
            .resource_mut::<UiDynamicImageSources>()
            .register(frame.source, UiDynamicSourceFormat::Rgba8);
    }
    world.insert_resource(frames);
}

fn attach(store: &mut UiDocumentStore, frame: &ThumbnailFrame, available: bool) {
    let Some(document) = store.get_mut(frame.target.canvas) else {
        return;
    };
    if let Ok(node) = document.resolve(frame.target.image) {
        document.set_dynamic_image_at(node, available.then_some(frame.source));
    }
    let _ = document.write_class(frame.target.container, "has-thumbnail", available);
}

fn pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    for frame in &world.resource::<ThumbnailFrames>().active {
        if sink.uploaded_revision(frame.source) == Some(frame.revision) {
            continue;
        }
        if let Err(error) = sink.submit(
            frame.source,
            UiDynamicFrame {
                width: frame.image.width(),
                height: frame.image.height(),
                revision: frame.revision,
                payload: UiDynamicFramePayload::Rgba8(frame.image.as_raw()),
            },
        ) {
            tracing::error!(%error, asset = %frame.target.asset, "editor thumbnail upload failed");
        }
    }
}
