use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_ui_mount::canvas_state::UiFontAssets;
use acacia_ui_mount::test_support::{Work, take};
use acacia_ui_paint::{
    UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
use acacia_ui_text::{FontSystem, GlyphAtlas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {
    acacia_ui_api::{UiCollectionFieldId, UiCollectionId},
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UiBindingValue, UiCollectionRecord,
        UiDocumentStore, UiSelectionKey, replace_presentation_collection,
    },
};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::UiFrameContext,
    acacia_ui_mount::systems::animation::ui_animation_system,
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_font_asset_sync_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system,
    acacia_ui_mount::systems::transitions::ui_transition_system,
    acacia_ui_mount::systems::ui_frame_context_system,
};

use super::{CanvasMode, SIZE, render_configured};

struct Case {
    name: &'static str,
    template: &'static str,
    css: &'static str,
    virtual_list: bool,
    font_arrival: bool,
}

impl Case {
    fn markup(&self) -> String {
        let view = if self.virtual_list {
            "<list-view id=\"list\" data-items=\"rows\" data-item-template=\"row\" item-height=\"12\" overscan=\"1\"></list-view>"
        } else {
            "<div id=\"list\" data-items=\"rows\" data-item-template=\"row\"></div>"
        };
        format!(
            r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#list {{ position: absolute; left: 4px; top: 4px; width: 56px; height: 44px;
    overflow: hidden; background-color: #102030; color: white;
    font-size: 8px; line-height: 10px; }}
.row {{ width: 56px; min-height: 12px; background-color: #245634; }}
.row:nth-child(even) {{ background-color: #563424; }}
{css}
</style><ui-template name="row">{template}</ui-template></head><body>{view}</body></html>"#,
            css = self.css,
            template = self.template,
        )
    }

    fn initial(&self) -> Vec<UiCollectionRecord> {
        (0..if self.virtual_list { 20 } else { 3 })
            .map(record)
            .collect()
    }

    fn final_records(&self) -> Vec<UiCollectionRecord> {
        let mut records = if self.virtual_list {
            (3..23).map(record).collect::<Vec<_>>()
        } else {
            vec![record(2), record(3), record(1)]
        };
        if self.virtual_list {
            records.swap(3, 4);
        }
        records
    }
}

struct Fixture {
    world: World,
    entity: Entity,
}

impl Fixture {
    fn new(case: &Case, font_loaded: bool) -> Self {
        let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
        let compiled = acacia_ui_compiler::compile_ui_document(
            "retained-collections.html",
            &case.markup(),
            &manifest,
        )
        .unwrap();
        let state = build_canvas_state_from_doc(
            &compiled,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [SIZE as f32; 2],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 1.0,
                world_size: [1.0; 2],
                depth_test: false,
                face_camera: false,
            },
        );
        let mut world = World::new();
        world.insert_resource(WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor: 1.0,
            ..Default::default()
        });
        world.insert_resource(UiFrameContext::default());
        world.insert_resource(UiDocumentStore::new());
        world.insert_resource(FontSystem::new());
        world.insert_resource(GlyphAtlas::new());
        world.insert_resource(UiDrawList::new());
        world.insert_resource(UiOverlayDrawList::new());
        world.insert_resource(UiScreenCameraDrawList::new());
        world.insert_resource(UiWorldSpaceDrawList::new());
        let entity = world.spawn();
        world
            .resource_mut::<UiDocumentStore>()
            .insert(entity, state);
        let mut fixture = Self { world, entity };
        if font_loaded {
            fixture.load_font();
        }
        fixture
    }

    fn replace(&mut self, records: Vec<UiCollectionRecord>) {
        let state = self
            .world
            .resource_mut::<UiDocumentStore>()
            .get_mut(self.entity)
            .unwrap();
        replace_presentation_collection(state, UiCollectionId::from_name("rows"), records).unwrap();
    }

    fn settle(&mut self) {
        ui_frame_context_system(&mut self.world);
        ui_style_resolution_system(&mut self.world);
        ui_transition_system(&mut self.world);
        ui_animation_system(&mut self.world);
        ui_layout_system(&mut self.world);
        ui_text_shaping_system(&mut self.world);
        ui_paint_system(&mut self.world);
    }

    fn scroll(&mut self) {
        let state = self
            .world
            .resource_mut::<UiDocumentStore>()
            .get_mut(self.entity)
            .unwrap();
        let list = state.element_handle("list").unwrap();
        acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
            state,
            None,
            self.entity,
            list,
            [0.0, 24.0],
        )
        .unwrap();
        self.settle();
    }

    fn load_font(&mut self) {
        let before = self.world.resource::<FontSystem>().face_count();
        let mut server = acacia_loader::AssetServer::new();
        server.register_loader(acacia_ui_text::FontLoader);
        let id = acacia_core::AssetId::new();
        let handle = server.load_from_bytes::<acacia_ui_text::Font>(
            id,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../acacia-ui-text/src/tests/fixtures/font-face/NotoSerif-Regular.ttf"
            )),
        );
        let mut pending = UiFontAssets::new();
        pending.catalog_scanned = true;
        pending.handles.insert(id, handle);
        self.world.insert_resource(server);
        self.world.insert_resource(pending);
        ui_font_asset_sync_system(&mut self.world);
        assert!(self.world.resource::<FontSystem>().face_count() > before);
    }

    fn pixels(&mut self, gpu: &GpuDevice) -> Vec<u8> {
        let list = self.world.remove_resource::<UiDrawList>().unwrap();
        assert!(!list.rect_instances.is_empty());
        assert!(!list.text_instances.is_empty());
        let entries = self.world.remove_resource::<UiOverlayDrawList>().unwrap();
        let atlas = self.world.remove_resource::<GlyphAtlas>().unwrap();
        render_configured(
            gpu,
            list,
            TextureFormat::Rgba8Unorm,
            CanvasMode::Overlay,
            |world| {
                world.insert_resource(entries);
                world.insert_resource(atlas);
            },
        )
    }
}

fn record(value: i64) -> UiCollectionRecord {
    UiCollectionRecord::new(
        UiSelectionKey::Integer(value),
        vec![(
            UiCollectionFieldId::from_name("label"),
            UiBindingValue::Text(format!("Row {value}")),
        )],
    )
}

#[test]
fn retained_collection_layout_preserves_streamed_pixels_without_rebuilding_the_canvas() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let cases = [
        Case {
            name: "reorder and nested inline content",
            template: r#"<div id="row" class="row" data-item-key="$key">A <span class="accent"><span id="label" data-bind-text="$item.label">label</span></span> Z</div>"#,
            css: ".accent { color: #ffcc22; background-color: #224488; }",
            virtual_list: false,
            font_arrival: false,
        },
        Case {
            name: "generated boxes, clipping and font arrival",
            template: r#"<div id="row" class="row" data-item-key="$key"><div class="clip"><div id="label" data-bind-text="$item.label">label</div></div></div>"#,
            css: ".row { display: flex; font-family: 'Noto Serif'; } .row::before { content: '+'; width: 6px; height: 12px; background-color: #882244; } .row::after { content: '!'; width: 5px; height: 12px; color: #ffff00; } .clip { width: 24px; height: 10px; overflow: hidden; } #label { width: 48px; }",
            virtual_list: false,
            font_arrival: true,
        },
        Case {
            name: "virtual list replacement, reorder and scroll",
            template: r#"<div id="row" class="row" data-item-key="$key"><span id="label" data-bind-text="$item.label">label</span></div>"#,
            css: ".row { height: 12px; }",
            virtual_list: true,
            font_arrival: false,
        },
    ];
    let mut scaffold_rebuilds = Vec::new();
    for case in cases {
        let mut streamed = Fixture::new(&case, false);
        streamed.replace(case.initial());
        streamed.settle();
        let _ = take();

        streamed.replace(case.final_records());
        if case.font_arrival {
            streamed.load_font();
        }
        streamed.settle();
        if case.virtual_list {
            streamed.scroll();
        }
        let rebuilds = take()
            .into_iter()
            .filter(|work| matches!(work, Work::Scaffold))
            .count();
        scaffold_rebuilds.push((case.name, rebuilds));
        let actual = streamed.pixels(&gpu);

        let mut fresh = Fixture::new(&case, case.font_arrival);
        fresh.replace(case.final_records());
        fresh.settle();
        if case.virtual_list {
            fresh.scroll();
        }
        let expected = fresh.pixels(&gpu);
        assert!(
            expected
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3].iter().any(|&channel| channel != 0))
        );
        let changed = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
            .filter(|(actual, expected)| actual != expected)
            .count();
        assert!(
            actual == expected,
            "{}: {changed} changed pixels",
            case.name
        );
    }
    assert!(
        scaffold_rebuilds.iter().all(|(_, count)| *count == 0),
        "a warmed collection must retain its layout ownership: {scaffold_rebuilds:?}"
    );
}
