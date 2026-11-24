use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_ui::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentStore};
use acacia_ui_api::UiElementId;

pub const MARKUP: &str = r#"<div id="parent" style="width: 400px; height: 200px; padding: 10px; flex-direction: column;">
<div id="first" style="width: 100px; height: 40px; flex-shrink: 0; opacity: 1; background-color: white;
translate: 0px 0px; scale: 1 1; rotate: 0deg;
background-image: url(test/tween-wide); background-size: 40px 10px;
background-position: right 10% bottom 5px;"></div>
<div id="second" style="width: 50%; height: 40px; flex-shrink: 0; opacity: 1; background-color: black;
translate: 25% 50%; transform-origin: 50% 50%;"></div>
<img id="image" src="test/tween-wide" style="width: 100px; height: 60px; flex-shrink: 0;
object-fit: contain; object-position: 50% 50%;" /></div>"#;

pub fn install(world: &mut World) -> (Entity, UiElementId, UiElementId) {
    let document = document(false);
    let mode = RenderMode::ScreenSpaceOverlay;
    let scale_mode = CanvasScaleMode::ConstantPixelSize;
    let target_window = acacia_window::PRIMARY_WINDOW_ID;
    let screen_match_mode = CanvasScreenMatchMode::MatchWidthOrHeight;
    let state = acacia_ui::systems::build_canvas_state_from_doc(
        &document,
        None,
        acacia_ui::systems::UICanvasBuildConfig {
            mode,
            scale_mode,
            target_window,
            screen_match_mode,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [800., 600.],
            match_width_or_height: 0.5,
            pixels_per_unit: 100.,
            world_size: [8., 6.],
            depth_test: false,
            face_camera: false,
        },
    );
    let first = state.element_handle("first").unwrap();
    let second = state.element_handle("second").unwrap();
    world.register_component::<UICanvas>("UICanvas");
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UICanvas {
            document: Handle::new(AssetId::new()),
            mode,
            scale_mode,
            target_window,
            screen_match_mode,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [800., 600.],
            match_width_or_height: 0.5,
            pixels_per_unit: 100.,
            world_size: [8., 6.],
            depth_test: false,
            face_camera: false,
        },
    );
    if world.get_resource::<UiDocumentStore>().is_none() {
        world.insert_resource(UiDocumentStore::default());
    }
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(canvas, state);
    world.insert_resource(acacia_window::WindowState {
        width: 800,
        height: 600,
        ..Default::default()
    });
    settle(world);
    (canvas, first, second)
}

pub fn settle(world: &mut World) {
    acacia_ui::systems::ui_style_resolution_system(world);
    acacia_ui::systems::ui_layout_system(world);
}

pub fn document(replaced: bool) -> acacia_ui::CompiledUiDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let markup = if replaced {
        MARKUP.replace("opacity: 1", "opacity: 0.75")
    } else {
        MARKUP.to_owned()
    };
    acacia_ui_compiler::compile_ui_document("test/tween.html", &markup, &manifest).unwrap()
}

#[allow(dead_code)]
pub fn image_metrics(world: &mut World, size: [f32; 2]) {
    let images = std::collections::HashMap::from([(
        acacia_ui_paint::UiImageSource::Asset("test/tween-wide".into()),
        acacia_ui_paint::ResolvedUiImage {
            uv_min: [0., 0.],
            uv_max: [1., 1.],
            size_px: size,
        },
    )]);
    let mut metrics = acacia_ui_paint::UiImageMetrics::default();
    metrics.replace_resolved(&images);
    world.insert_resource(metrics);
}
