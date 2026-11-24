#![cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-tweening"
))]

use acacia_ecs::World;
use acacia_editor_host::tween_preview::{
    TweenPreviewBinding, TweenPreviewTarget, resolve_bindings,
};
use acacia_tween::{TweenClip, TweenPreview, TweenTarget, TweenValueKind};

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

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn camera_and_renderer_material_preview_restore_the_same_native_fields() {
    use acacia_material::{MaterialStore, PbrMaterial};
    use acacia_render3d::{Camera3D, MaterialId, MeshRenderer3D, Projection};
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    let node = world.spawn();
    let material = MaterialId(acacia_core::AssetId::new());
    let mut store = MaterialStore::new();
    store.insert(
        material,
        PbrMaterial {
            roughness: 0.8,
            ..Default::default()
        },
    );
    world.insert_resource(store);
    let camera = Camera3D::default();
    let original = camera.projection;
    world.add_component(node, camera);
    world.add_component(
        node,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    let bindings = resolve_bindings(
        &world,
        &[
            binding("fov", TweenPreviewTarget::CameraFieldOfView),
            binding(
                "roughness",
                TweenPreviewTarget::Material {
                    parameter: "roughness".into(),
                    kind: TweenValueKind::Scalar,
                },
            ),
            binding(
                "color",
                TweenPreviewTarget::Material {
                    parameter: "base_color".into(),
                    kind: TweenValueKind::Color,
                },
            ),
            binding(
                "hdr",
                TweenPreviewTarget::Material {
                    parameter: "emissive_color".into(),
                    kind: TweenValueKind::Vector4,
                },
            ),
        ],
        |_| Some(node),
    )
    .unwrap();
    let clip = scalar("fov", 0.5)
        .join(scalar("roughness", 0.2))
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::named("color").unwrap(),
                acacia_tween::TweenColor::BLACK,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::named("hdr").unwrap(),
                glam::Vec4::new(4., 6., 8., 1.),
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
        preview.seek(1.).unwrap();
        let Projection::Perspective { fov_y, .. } = preview
            .world()
            .get_component::<Camera3D>(node)
            .unwrap()
            .projection
        else {
            panic!("perspective")
        };
        assert_eq!(fov_y, 0.5);
        let store = preview.world().get_resource::<MaterialStore>().unwrap();
        let sampled = store
            .material(material)
            .unwrap()
            .as_any()
            .downcast_ref::<PbrMaterial>()
            .unwrap();
        assert_eq!(sampled.base_color, [0., 0., 0., 1.]);
        assert_eq!(sampled.emissive_color, [4., 6., 8.]);
        assert_eq!(
            preview
                .world()
                .get_resource::<MaterialStore>()
                .unwrap()
                .material(material)
                .unwrap()
                .as_any()
                .downcast_ref::<PbrMaterial>()
                .unwrap()
                .roughness,
            0.2
        );
    }
    assert_eq!(
        world.get_component::<Camera3D>(node).unwrap().projection,
        original
    );
    {
        let store = world.get_resource::<MaterialStore>().unwrap();
        let restored = store
            .material(material)
            .unwrap()
            .as_any()
            .downcast_ref::<PbrMaterial>()
            .unwrap();
        assert_eq!(restored.base_color, PbrMaterial::default().base_color);
        assert_eq!(
            restored.emissive_color,
            PbrMaterial::default().emissive_color
        );
    }
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .material(material)
            .unwrap()
            .as_any()
            .downcast_ref::<PbrMaterial>()
            .unwrap()
            .roughness,
        0.8
    );
    world.remove_component::<MeshRenderer3D>(node);
    assert!(
        resolve_bindings(
            &world,
            &[binding(
                "roughness",
                TweenPreviewTarget::Material {
                    parameter: "roughness".into(),
                    kind: TweenValueKind::Scalar
                }
            )],
            |_| Some(node)
        )
        .is_err()
    );
}

#[cfg(all(feature = "editor-package-acacia-audio", feature = "test-support"))]
#[test]
fn audio_preview_resolves_one_live_source_voice_and_rejects_ambiguity() {
    use acacia_audio::state::track_source;
    use acacia_audio::{
        AudioClip, AudioConfig, AudioSourceDomain, AudioSourceKey, AudioState, PlayOptions,
    };
    let mut world = World::new();
    let node = world.spawn();
    let (tx, _rx) = crossbeam_channel::bounded(4096);
    let mut audio = AudioState::new(tx, &AudioConfig::default());
    let source = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = audio.play(&source, &PlayOptions::default()).unwrap();
    let key = AudioSourceKey {
        entity: node,
        domain: AudioSourceDomain::Source3D,
    };
    track_source(&mut audio, key, vec![voice]);
    world.insert_resource(audio);
    let descriptions = [
        binding("volume", TweenPreviewTarget::AudioVolume),
        binding("pitch", TweenPreviewTarget::AudioPitch),
    ];
    let bindings = resolve_bindings(&world, &descriptions, |_| Some(node)).unwrap();
    let clip = scalar("volume", 0.).join(scalar("pitch", 2.)).unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
        preview.seek(0.5).unwrap();
        let audio = preview.world().get_resource::<AudioState>().unwrap();
        assert_eq!(audio.voice_volume(voice), Some(0.5));
        assert_eq!(audio.voice_playback_rate(voice), Some(1.5));
    }
    let audio = world.get_resource_mut::<AudioState>().unwrap();
    assert_eq!(audio.voice_volume(voice), Some(1.));
    assert_eq!(audio.voice_playback_rate(voice), Some(1.));
    let other = audio.play(&source, &PlayOptions::default()).unwrap();
    track_source(audio, key, vec![other]);
    assert!(resolve_bindings(&world, &descriptions, |_| Some(node)).is_err());
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn authored_ui_ids_resolve_native_styles_and_restore_overrides() {
    use acacia_app::App;
    use acacia_loader::Handle;
    use acacia_ui::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentStore, UiPlugin,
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
        acacia_ui::systems::ui_style_resolution_system(preview.world_mut());
        assert!((read(preview.world()) - 0.5).abs() < 0.001);
    }
    acacia_ui::systems::ui_style_resolution_system(&mut app.world);
    assert_eq!(read(&app.world), original);
    let rendered = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let observed = rendered.clone();
    app.add_exclusive_system(acacia_ecs::Phase::Render, move |world: &mut World| {
        observed.store(read(world).to_bits(), std::sync::atomic::Ordering::Relaxed);
    });
    let frame = acacia_editor_host::tween_preview::TweenFramePreview::new(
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
