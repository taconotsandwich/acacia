use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Phase, Resource, World};
use acacia_editor_host::session_thread::{
    forward_presentation, EditorWindowCanvases, SessionHandle,
};
use acacia_loader::Handle;
use acacia_ui::script::UiPresentationForwarder;
use acacia_ui::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount, UiDocumentStore,
    UiSelectionKey,
};

use crate::authoring::EditorAuthoring;

struct Panel {
    canvas: Entity,
    instance: u64,
    path: String,
    project: String,
    loaded: (AssetId, u64),
}

#[derive(Default)]
struct Panels {
    open: BTreeMap<String, Panel>,
    errors: BTreeMap<String, String>,
}

impl Resource for Panels {}

pub fn install(app: &mut App) {
    if app.world.get_resource::<Panels>().is_some() {
        return;
    }
    app.add_resource(Panels::default());
    app.add_resource(EditorWindowCanvases::default());
    app.add_resource(UiPresentationForwarder::default());
    app.add_exclusive_system(Phase::EarlyUpdate, sync);
    app.add_exclusive_system(Phase::Update, forward_presentation);
}

fn sync(world: &mut World) {
    let Some(session) = world
        .get_resource::<SessionHandle>()
        .map(|session| session.clone())
    else {
        return;
    };
    let desired: BTreeMap<_, _> = world
        .resource::<EditorAuthoring>()
        .declarations
        .windows
        .iter()
        .filter_map(|window| {
            window
                .document
                .as_ref()
                .map(|path| (window.id.clone(), (path.clone(), window.instance)))
        })
        .collect();
    let project = session.read().snapshot.project_path.clone();
    let mut panels = std::mem::take(world.resource_mut::<Panels>());
    let mut changed = false;
    panels.errors.retain(|id, _| desired.contains_key(id));
    panels.open.retain(|id, panel| {
        if desired
            .get(id)
            .is_some_and(|(_, instance)| *instance == panel.instance)
            && world.is_alive(panel.canvas)
        {
            return true;
        }
        world
            .resource_mut::<UiPresentationForwarder>()
            .withdraw(panel.canvas);
        world.resource_mut::<EditorWindowCanvases>().0.remove(id);
        world.despawn(panel.canvas);
        changed = true;
        false
    });
    for (id, (path, instance)) in desired {
        let target = {
            let store = world.resource::<UiDocumentStore>();
            let target = store.iter().find_map(|(canvas, document)| {
                let view = document.element_handle("dock-extensions")?;
                let element = document.collection_item_handle(
                    view,
                    &UiSelectionKey::Text(id.clone()),
                    "dock-extension",
                )?;
                Some(UICanvasMount {
                    host: *canvas,
                    element,
                })
            });
            target
        };
        if target.is_none() && !panels.open.contains_key(&id) {
            continue;
        }
        let previous = panels
            .open
            .get(&id)
            .filter(|panel| panel.path == path && panel.project == project)
            .map(|panel| panel.loaded);
        let request = path.clone();
        let loaded = session
            .with_services(move |services| services.load_window_document(&request, previous));
        match loaded {
            Some(Ok(Some((asset, loaded)))) => {
                panels.errors.remove(&id);
                let document = Handle::new(asset);
                assert!(document.set_loading());
                assert!(document.set_loaded(loaded.document));
                let canvas = if let Some(panel) = panels.open.get(&id) {
                    world.resource_mut::<UiDocumentStore>().remove(panel.canvas);
                    world
                        .get_component_mut::<UICanvas>(panel.canvas)
                        .unwrap()
                        .document = document;
                    panel.canvas
                } else {
                    let canvas = world.spawn();
                    world.add_component(
                        canvas,
                        UICanvas {
                            document,
                            mode: RenderMode::ScreenSpaceOverlay,
                            scale_mode: CanvasScaleMode::ConstantPixelSize,
                            target_window: acacia_window::PRIMARY_WINDOW_ID,
                            sort_order: 0,
                            target_camera: None,
                            world_placement: None,
                            reference_resolution: [1.0, 1.0],
                            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                            match_width_or_height: 0.5,
                            pixels_per_unit: 100.0,
                            world_size: [1.0, 1.0],
                            depth_test: false,
                            face_camera: false,
                        },
                    );
                    world
                        .resource_mut::<UiPresentationForwarder>()
                        .present(canvas);
                    world
                        .resource_mut::<EditorWindowCanvases>()
                        .0
                        .insert(id.clone(), canvas);
                    canvas
                };
                panels.open.insert(
                    id.clone(),
                    Panel {
                        canvas,
                        instance,
                        path,
                        project: project.clone(),
                        loaded: (asset, loaded.revision),
                    },
                );
                changed = true;
            }
            Some(Err(error)) if panels.errors.get(&id) != Some(&error) => {
                tracing::error!(window = id, %error, "editor window document failed to load");
                panels.errors.insert(id.clone(), error);
            }
            _ => {}
        }
        if let (Some(panel), Some(target)) = (panels.open.get(&id), target) {
            if world
                .get_component::<UICanvasMount>(panel.canvas)
                .as_deref()
                != Some(&target)
            {
                acacia_ui::set_canvas_mount(world, panel.canvas, Some(target))
                    .expect("a dock panel is a canvas mount");
                changed = true;
            }
        }
    }
    *world.resource_mut::<Panels>() = panels;
    if changed {
        world.resource::<FrameDemand>().request_frame();
    }
}
