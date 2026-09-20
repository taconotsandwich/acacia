use std::{collections::BTreeMap, sync::Arc};

use acacia_app::App;
use acacia_ecs::{Phase, Resource, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::thumbnails::{EditorThumbnails, ThumbnailTarget};
use acacia_ui::{UICanvas, UiDocumentStore};
use acacia_ui_paint::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFramePumps, UiDynamicFrameSink,
    UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId,
};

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
    let mut requests: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (target, _) in &targets {
        let assets = requests.entry(target.project.clone()).or_default();
        if !assets.contains(&target.asset) {
            assets.push(target.asset.clone());
        }
    }
    let session = world.resource::<SessionHandle>().clone();
    let images: BTreeMap<_, _> = requests
        .into_iter()
        .flat_map(|(project, assets)| {
            session
                .thumbnails(project.clone(), assets)
                .into_iter()
                .map(move |image| ((project.clone(), image.asset), image.image))
        })
        .collect();
    let mut frames = world.remove_resource::<ThumbnailFrames>().unwrap();
    let old = std::mem::take(&mut frames.active);
    for (target, source) in targets {
        let Some(image) = images.get(&(target.project.clone(), target.asset.clone())) else {
            continue;
        };
        let revision = old
            .iter()
            .find(|frame| frame.source == source && Arc::ptr_eq(&frame.image, image))
            .map(|frame| frame.revision)
            .unwrap_or_else(|| {
                frames.revision += 1;
                frames.revision
            });
        frames.active.push(ThumbnailFrame {
            target,
            source,
            image: image.clone(),
            revision,
        });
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
