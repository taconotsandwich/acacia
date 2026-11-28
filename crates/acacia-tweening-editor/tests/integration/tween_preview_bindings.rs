use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenPreview, TweenTarget, TweenValueKind};
use acacia_tweening_editor::tween_preview::bindings::resolve_bindings;
use acacia_tweening_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};

fn binding(name: &str, target: TweenPreviewTarget) -> TweenPreviewBinding {
    TweenPreviewBinding {
        name: name.into(),
        node_id: "node".into(),
        target,
    }
}
fn scalar(name: &str, end: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::named(name).unwrap(),
        end,
        1.,
        Default::default(),
    )
    .unwrap()
}

#[test]
fn authored_ui_ids_resolve_native_styles_and_restore_overrides() {
    use acacia_app::App;
    use acacia_loader::Handle;
    use acacia_ui::UiPlugin;
    use acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentStore,
    };
    let mut app = App::new();
    app.add_plugin(UiPlugin);
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let document = acacia_ui_compiler::compile_ui_document(
        "preview.html",
        "<div id=\"box\" style=\"width:100px;height:100px;opacity:0.8\"></div>",
        &manifest,
    )
    .unwrap();
    let handle = Handle::new(acacia_core::AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    let node = app.world.spawn();
    app.world.add_component(
        node,
        UICanvas {
            document: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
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
    app.update();
    let descriptions = [binding(
        "opacity",
        TweenPreviewTarget::Ui {
            element: "box".into(),
            property: "opacity".into(),
            kind: TweenValueKind::Scalar,
        },
    )];
    let bindings = resolve_bindings(&app.world, &descriptions, |_| Some(node)).unwrap();
    let read = move |world: &World| {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let doc = store.get(node).unwrap();
        doc.style(doc.resolve(doc.element_handle("box").unwrap()).unwrap())
            .opacity
    };
    let original = read(&app.world);
    {
        let mut preview =
            TweenPreview::begin(&mut app.world, &scalar("opacity", 0.2), &bindings).unwrap();
        preview.seek(0.5).unwrap();
        acacia_ui_mount::systems::style::ui_style_resolution_system(preview.world_mut());
        assert!((read(preview.world()) - 0.5).abs() < 0.001);
    }
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut app.world);
    assert_eq!(read(&app.world), original);
    let rendered = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let observed = rendered.clone();
    app.add_exclusive_system(acacia_ecs::Phase::Render, move |world: &mut World| {
        observed.store(read(world).to_bits(), std::sync::atomic::Ordering::Relaxed);
    });
    let frame = acacia_tweening_editor::tween_preview::frame::TweenFramePreview::new(
        &mut app.world,
        scalar("opacity", 0.2),
        bindings,
        0.5,
    )
    .unwrap();
    frame.render(&mut app).unwrap();
    assert!(
        (f32::from_bits(rendered.load(std::sync::atomic::Ordering::Relaxed)) - 0.5).abs() < 0.001
    );
    assert_eq!(read(&app.world), original);
    assert!(
        resolve_bindings(
            &app.world,
            &[binding(
                "bad",
                TweenPreviewTarget::Ui {
                    element: "missing".into(),
                    property: "opacity".into(),
                    kind: TweenValueKind::Scalar
                }
            )],
            |_| Some(node)
        )
        .is_err()
    );
}
