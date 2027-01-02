use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_input::mapping::{Binding, BindingSource};
use acacia_input::provider::{InputDeviceDescription, MockProvider};
use acacia_input::raw::TextInputEvent;
use acacia_input::{ControlPathInterner, Input, InputDeviceId, InputProvider, RawInputEvent, engine::InputState};
use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::{UICollectionRecord, UIDocumentStore, UISelectionKey};
use acacia_ui_mount::presentation::try_presentation_set_scroll_offset;
use acacia_ui_mount::systems::{ui_layout_system, ui_style_resolution_system};
use acacia_ui_mount::{RenderMode, UIBindingValue, UICanvas, replace_presentation_collection};
use acacia_ui_paint::{ResolvedUIImage, UIImageMetrics, UIImageSource};

struct DualPadProvider {
    inner: MockProvider,
    xbox_glyph: AssetId,
    ps_glyph: AssetId,
}

impl InputProvider for DualPadProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.inner.poll(events, text_events, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        self.inner.devices()
    }
    fn display_name(&self, _device_id: InputDeviceId, control: &str) -> Option<Cow<'_, str>> {
        match control {
            "Gamepad/South" => Some(Cow::Borrowed("A")),
            "Gamepad/East" => Some(Cow::Borrowed("Cross")),
            _ => None,
        }
    }
    fn glyph(&self, _device_id: InputDeviceId, control: &str) -> Option<AssetId> {
        match control {
            "Gamepad/South" => Some(self.xbox_glyph),
            "Gamepad/East" => Some(self.ps_glyph),
            _ => None,
        }
    }
    fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: InputDeviceId) {}
}

fn setup_app() -> (acacia_app::App, AssetId, AssetId) {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::UIPlugin);
    app.world.insert_resource(acacia_window::WindowState {
        width: 400,
        height: 300,
        scale_factor: 1.0,
        ..Default::default()
    });
    let xbox_glyph = AssetId::new();
    let ps_glyph = AssetId::new();
    let mut input = InputState::new();
    input.enable_ui_actions();
    input.action_maps.schemes = vec![
        acacia_input::engine::control_scheme_new("Xbox", vec!["Gamepad".to_owned()], true),
        acacia_input::engine::control_scheme_new("PlayStation", vec!["Gamepad".to_owned()], false),
        acacia_input::engine::control_scheme_new("KeyboardMouse", vec!["Keyboard".to_owned()], false),
    ];
    let submit_id = input.action_maps.action_id("UI/Submit").unwrap();
    input.action_maps.maps.get_mut("UI").unwrap().bindings.insert(
        submit_id,
        vec![
            Binding {
                id: Some("xbox".to_owned()),
                source: BindingSource::Simple {
                    path: "Gamepad/South".to_owned(),
                },
                scheme: "Xbox".to_owned(),
                processors: Vec::new(),
                interaction: None,
            },
            Binding {
                id: Some("ps".to_owned()),
                source: BindingSource::Simple {
                    path: "Gamepad/East".to_owned(),
                },
                scheme: "PlayStation".to_owned(),
                processors: Vec::new(),
                interaction: None,
            },
            Binding {
                id: Some("kb".to_owned()),
                source: BindingSource::Simple {
                    path: "Keyboard/Enter".to_owned(),
                },
                scheme: "KeyboardMouse".to_owned(),
                processors: Vec::new(),
                interaction: None,
            },
        ],
    );
    input.set_provider(Box::new(DualPadProvider {
        inner: MockProvider::with_devices(vec![InputDeviceDescription {
            id: InputDeviceId(1),
            layout: "Gamepad".into(),
            name: "Gamepad".to_owned(),
            platform_user: None,
            controls: Vec::new(),
        }]),
        xbox_glyph,
        ps_glyph,
    }));
    input.add_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
    let user = input.primary_user();
    input.set_scheme(user, "Xbox").unwrap();
    input.poll_tick(0.016).unwrap();
    app.world.insert_resource(input.into_input());

    let mut metrics = UIImageMetrics::default();
    metrics.replace_resolved(&HashMap::from([
        (
            UIImageSource::Key(xbox_glyph.to_string()),
            ResolvedUIImage {
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                size_px: [24.0, 24.0],
            },
        ),
        (
            UIImageSource::Key(ps_glyph.to_string()),
            ResolvedUIImage {
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                size_px: [32.0, 20.0],
            },
        ),
    ]));
    app.world.insert_resource(metrics);
    (app, xbox_glyph, ps_glyph)
}

fn spawn_canvas(app: &mut acacia_app::App, markup: &str) -> Entity {
    let doc = Arc::new(acacia_ui_mount::test_support::document(markup));
    let handle = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, (*doc).clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        UICanvas::default()
            .with_document_id_handle(handle)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::canvas::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(400.0, 300.0))
            .with_screen_match_mode(acacia_ui_mount::canvas::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(true)
            .with_face_camera(false),
    );
    entity
}

fn record(id: i64, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        UISelectionKey::Integer(id),
        vec![(
            UICollectionFieldId::from_name("label"),
            UIBindingValue::text(label.to_owned()),
        )],
    )
}

fn size_of(world: &acacia_ecs::World, state: &acacia_ui_mount::MountedUIInstance, node: Entity) -> [f32; 2] {
    let rect = state.layout_rect(world, node).unwrap();
    [rect.width(), rect.height()]
}

#[test]
fn input_prompts_inside_eager_and_virtual_collections_sync_resize_and_cleanup() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 400px; height: 300px; }",
        "#vlist { height: 60px; overflow-y: auto; }",
        ".row { height: 30px; display: flex; flex-direction: row; align-items: center; }",
        "</style><template name=\"prompt-row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\">",
        "<kbd id=\"prompt\" acacia-input-action=\"UI/Submit\"></kbd>",
        "<span id=\"label\" acacia-bind-text=\"$item.label\"></span>",
        "</div></template></head><body>",
        "<div id=\"eager\" acacia-items=\"eager\" acacia-item-template=\"prompt-row\"></div>",
        "<acacia-list-view id=\"vlist\" acacia-items=\"virtual\" ",
        "acacia-item-template=\"prompt-row\" acacia-overscan=\"0\"></acacia-list-view>",
        "</body></html>",
    );
    let (mut app, xbox_glyph, ps_glyph) = setup_app();
    let canvas_entity = spawn_canvas(&mut app, markup);
    app.update();

    let eager_id = UICollectionId::from_name("eager");
    let virtual_id = UICollectionId::from_name("virtual");
    let virtual_records: Vec<_> = (0..10).map(|i| record(i, &format!("Row {i}"))).collect();
    UIDocumentStore::with_instance_mut(&mut app.world, canvas_entity, |world, state| {
        replace_presentation_collection(world, state, eager_id, vec![record(1, "Accept"), record(2, "Confirm")])
            .unwrap();
        replace_presentation_collection(world, state, virtual_id, virtual_records).unwrap();
    });
    app.update();

    let (eager_img_1, eager_img_2, vrow_0_img) = {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas_entity).unwrap();
        let views = UIWorldViews::new(&app.world);
        let view = views.tree(state);
        let eager = state.element_handle(&app.world, "eager").unwrap();
        let vlist = state.element_handle(&app.world, "vlist").unwrap();
        let kbd_1 = state
            .collection_item_handle(&app.world, eager, &UISelectionKey::Integer(1), "prompt")
            .unwrap();
        let kbd_2 = state
            .collection_item_handle(&app.world, eager, &UISelectionKey::Integer(2), "prompt")
            .unwrap();
        let vkbd_0 = state
            .collection_item_handle(&app.world, vlist, &UISelectionKey::Integer(0), "prompt")
            .unwrap();
        let img_1 = view.element_children(kbd_1).next().unwrap_or_else(|| {
            panic!(
                "missing prompt img: text={:?} display={:?} control={:?} device={:?} glyph={:?}",
                state.direct_text_content(&app.world, kbd_1),
                view.value(kbd_1, "data-display-name"),
                view.value(kbd_1, "data-control-path"),
                view.value(kbd_1, "data-device-kind"),
                view.value(kbd_1, "data-glyph"),
            )
        });
        let img_2 = view.element_children(kbd_2).next().unwrap();
        let vimg_0 = view.element_children(vkbd_0).next().unwrap();
        assert_eq!(view.value(img_1, "src"), Some(xbox_glyph.to_string().as_str()));
        assert_eq!(view.value(img_1, "alt"), Some("A"));
        assert_eq!(size_of(&app.world, state, kbd_1), [24.0, 24.0]);
        assert_eq!(size_of(&app.world, state, img_1), [24.0, 24.0]);
        assert_eq!(size_of(&app.world, state, vkbd_0), [24.0, 24.0]);
        assert_eq!(size_of(&app.world, state, vimg_0), [24.0, 24.0]);
        (img_1, img_2, vimg_0)
    };

    // Switch active input scheme to PlayStation and confirm eager + virtual prompts update and resize.
    {
        let mut input = app.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        let user = input.primary_user();
        input.set_scheme(user, "PlayStation").unwrap();
    }
    app.update();
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas_entity).unwrap();
        let views = UIWorldViews::new(&app.world);
        let view = views.tree(state);
        let eager = state.element_handle(&app.world, "eager").unwrap();
        let vlist = state.element_handle(&app.world, "vlist").unwrap();
        let kbd_1 = state
            .collection_item_handle(&app.world, eager, &UISelectionKey::Integer(1), "prompt")
            .unwrap();
        let vkbd_0 = state
            .collection_item_handle(&app.world, vlist, &UISelectionKey::Integer(0), "prompt")
            .unwrap();
        assert_eq!(view.value(eager_img_1, "src"), Some(ps_glyph.to_string().as_str()));
        assert_eq!(view.value(eager_img_1, "alt"), Some("Cross"));
        assert_eq!(size_of(&app.world, state, kbd_1), [32.0, 20.0]);
        assert_eq!(size_of(&app.world, state, eager_img_1), [32.0, 20.0]);
        assert_eq!(size_of(&app.world, state, vkbd_0), [32.0, 20.0]);
        assert_eq!(size_of(&app.world, state, vrow_0_img), [32.0, 20.0]);
    }

    // Scroll the virtual list so row 0 leaves and row 8 enters; sync runs inside the same layout pass.
    UIDocumentStore::with_instance_mut(&mut app.world, canvas_entity, |world, state| {
        let vlist = state.element_handle(world, "vlist").unwrap();
        try_presentation_set_scroll_offset(world, state, None, canvas_entity, vlist, [0.0, 240.0]).unwrap();
    });
    ui_style_resolution_system(&mut app.world);
    ui_layout_system(&mut app.world);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas_entity).unwrap();
        let views = UIWorldViews::new(&app.world);
        let view = views.tree(state);
        let vlist = state.element_handle(&app.world, "vlist").unwrap();
        let vkbd_8 = state
            .collection_item_handle(&app.world, vlist, &UISelectionKey::Integer(8), "prompt")
            .unwrap();
        let vimg_8 = view
            .element_children(vkbd_8)
            .next()
            .expect("newly scrolled row has prompt image");
        assert_eq!(view.value(vimg_8, "src"), Some(ps_glyph.to_string().as_str()));
        assert_eq!(size_of(&app.world, state, vkbd_8), [32.0, 20.0]);
        assert_eq!(size_of(&app.world, state, vimg_8), [32.0, 20.0]);
        assert!(!app.world.is_alive(vrow_0_img), "scrolled-out prompt image despawned");
    }

    // Removing eager item 2 despawns its prompt <img> with zero orphan entities.
    UIDocumentStore::with_instance_mut(&mut app.world, canvas_entity, |world, state| {
        replace_presentation_collection(world, state, eager_id, vec![record(1, "Accept")]).unwrap();
    });
    assert!(!app.world.is_alive(eager_img_2));
    assert!(app.world.is_alive(eager_img_1));

    // Switching to KeyboardMouse hides the prompt <img> and shows text.
    {
        let mut input = app.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        let user = input.primary_user();
        input.set_scheme(user, "KeyboardMouse").unwrap();
    }
    app.update();
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas_entity).unwrap();
        let eager = state.element_handle(&app.world, "eager").unwrap();
        let kbd_1 = state
            .collection_item_handle(&app.world, eager, &UISelectionKey::Integer(1), "prompt")
            .unwrap();
        assert!(state.is_hidden_at(&app.world, eager_img_1));
        assert_eq!(state.direct_text_content(&app.world, kbd_1).as_deref(), Some("Enter"));
    }
}
