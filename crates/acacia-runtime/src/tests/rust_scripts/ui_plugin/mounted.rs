use super::*;
use acacia_app::Plugin;
use acacia_loader::{
    loader::{AssetLoader, LoadContext},
    Handle,
};
use acacia_ui::{
    CanvasScaleMode, CanvasScreenMatchMode, CompiledUiDocumentLoader, RenderMode, UICanvas,
    UiPlugin, UiSelectionKey,
};
use acacia_window::{WindowCommands, WindowId, WindowState, Windows, PRIMARY_WINDOW_ID};

const MARKUP: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#title, #input { display: block; width: 180px; height: 24px; }
#view { width: 180px; height: 60px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }
</style><ui-template name="row"><label id="label" class="row"
data-item-key="$key" data-bind-text="$item.label"></label></ui-template></head>
<body><label id="title" data-bind-text="caption">authored</label>
<input id="input" type="text" value="initial" />
<list-view id="view" data-items="rows" data-item-template="row"></list-view>
</body></html>"#;

fn canvas(app: &mut App, target_window: WindowId) -> Entity {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let bytes = acacia_ui_compiler::compile_ui_document("conformance.html", MARKUP, &manifest)
        .unwrap()
        .to_bytes();
    let id = acacia_core::AssetId::new();
    let document = CompiledUiDocumentLoader
        .load(&bytes, &mut LoadContext::new(id))
        .unwrap();
    let handle = Handle::new(id);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [320.0, 240.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );
    entity
}

#[test]
fn a_packaged_script_mutates_compiled_mounts_and_rejects_recycled_handles() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-ui-plugin");
    let mut app = App::new();
    assert_eq!(app.load_dylib_plugin(&dylib).unwrap(), LIB);
    reset_counters(&app, LIB, RESET);
    UiPlugin.build(&mut app);
    let primary = WindowState {
        width: 320,
        height: 240,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(primary.clone());
    let secondary = WindowId(27);
    windows.insert(WindowState {
        id: secondary,
        width: 640,
        height: 480,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    app.add_resource(primary);
    app.add_resource(windows);
    app.add_resource(WindowCommands::default());
    app.add_resource(acacia_input::InputResource::new());
    let canvases = [
        canvas(&mut app, PRIMARY_WINDOW_ID),
        canvas(&mut app, secondary),
    ];
    app.run_once();
    assert_eq!(
        app.world
            .resource::<UiPresentationSnapshot>()
            .documents()
            .len(),
        2
    );
    wire_native_rust_scripts(&mut app, &[]).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "script_ui_plugin::MountedDriver");
    run_native_boot_attach(&mut app).unwrap();
    for _ in 0..7 {
        app.update();
    }
    assert_eq!(read_u32(&app, LIB, b"script_ui_plugin_mounted_stage\0"), 6);
    let instance = read_u64(&app, b"script_ui_plugin_mounted_instance\0");
    {
        let store = app.world.resource::<UiDocumentStore>();
        for entity in canvases {
            let state = store.get(entity).unwrap();
            let title = state.element_handle("title").unwrap();
            let changed = state.document_instance().get() == instance;
            assert_eq!(
                acacia_ui::presentation_text(state, title).unwrap(),
                if changed {
                    "bound in the plugin"
                } else {
                    "authored"
                }
            );
            let records = acacia_ui::presentation_collection(
                state,
                acacia_ui::UiCollectionId::from_name("rows"),
            )
            .unwrap();
            assert_eq!(records.len(), usize::from(changed));
            if changed {
                let label = state
                    .collection_item_handle(
                        state.element_handle("view").unwrap(),
                        &UiSelectionKey::Integer(2),
                        "label",
                    )
                    .unwrap();
                assert_eq!(
                    acacia_ui::presentation_text(state, label).unwrap(),
                    "written after recycling"
                );
            }
        }
    }
    for entity in canvases {
        app.world.despawn(entity);
    }
    app.update();
    assert!(app
        .world
        .resource::<UiPresentationSnapshot>()
        .documents()
        .is_empty());
}
