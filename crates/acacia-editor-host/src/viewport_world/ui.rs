use std::collections::HashSet;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::{AssetLoader, HandleState, LoadContext};

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_ui::UiPlugin);
}

pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(acacia_ui_paint::UiWorldSpaceFeature::default()));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiScreenCameraFeature));
}

pub fn hydrate_ui_document_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let mut pending = HashSet::new();
    world.for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_, canvas| {
        let id = canvas.document.id();
        if id != AssetId::NIL {
            pending.insert(id);
        }
    });

    if pending.is_empty() {
        return 0;
    }

    let mut loaded = 0;
    let loader = acacia_ui::CompiledUiDocumentLoader;
    for asset_id in pending {
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader.load(&bytes, &mut ctx) {
            Ok(document) => document,
            Err(_) => continue,
        };
        {
            let Some(assets) = world.get_resource_mut::<acacia_ui::UiDocumentAssets>() else {
                continue;
            };
            assets.insert(asset_id, document.clone());
        }
        let mut handles = Vec::new();
        world.for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_, canvas| {
            if canvas.document.id() == asset_id {
                handles.push(canvas.document.clone());
            }
        });
        for handle in handles {
            match handle.state() {
                HandleState::Loaded => {
                    handle.reload_with(document.clone());
                }
                HandleState::Loading => {
                    handle.set_loaded(document.clone());
                }
                HandleState::NotLoaded => {
                    handle.set_loading();
                    handle.set_loaded(document.clone());
                }
                HandleState::Failed | HandleState::Missing => {}
            }
        }
        loaded += 1;
    }
    loaded
}
