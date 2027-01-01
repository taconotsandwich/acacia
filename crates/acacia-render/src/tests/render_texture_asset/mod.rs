use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::ChangeReader;

use super::*;

fn encoded_render_texture_asset(width: i64, height: i64, format: i64) -> Vec<u8> {
    acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(width)),
        ("height".into(), Value::Integer(height)),
        ("format".into(), Value::Integer(format)),
    ])))
    .unwrap()
}

#[test]
fn render_texture_assets_reject_invalid_extents_and_non_color_formats() {
    for (width, height, format, valid) in [
        (32, 16, 0, true),
        (32, 16, 1, true),
        (0, 16, 0, false),
        (32, 0, 0, false),
        (32, 16, 2, false),
        (32, 16, 255, false),
    ] {
        let bytes = encoded_render_texture_asset(width, height, format);
        let mut context = LoadContext::new(AssetId::NIL);
        assert_eq!(RenderTextureAssetLoader.load(&bytes, &mut context).is_ok(), valid);
    }
}

#[test]
fn a_render_texture_field_describes_one_render_texture_asset_reference() {
    let render_texture = acacia_api_desc::FieldType::AssetRef {
        asset_type: Some(acacia_api_desc::DescriptorRef::new(
            acacia_api_desc::DescriptorKey::new("acacia.render.rendertexture").unwrap(),
        )),
    };
    let fields = RenderTextureAssetField::group_fields("targetTexture", "Target Texture");
    let described: Vec<(&str, &acacia_api_desc::FieldType)> =
        fields.iter().map(|field| (field.name.as_str(), &field.ty)).collect();
    assert_eq!(described, [("targetTexture", &render_texture)]);
}

#[test]
fn saved_field_round_trips_asset_and_nil_and_saves_runtime_render_targets_as_nil() {
    let asset_id = AssetId::from_stable_name("saved-camera-target");
    let asset_ref = TextureRef::from(AssetRef::<RenderTexture>::new(asset_id));

    let mut table = Table::new();
    RenderTextureAssetField::encode_group(&asset_ref, "TargetTexture", &mut table);
    assert_eq!(
        table.get("TargetTexture").and_then(Value::as_str),
        Some(asset_id.to_string().as_str())
    );
    let decoded = RenderTextureAssetField::decode_group("Camera", "TargetTexture", &table).unwrap();
    assert_eq!(decoded, asset_ref);

    let mut nil_table = Table::new();
    RenderTextureAssetField::encode_group(&TextureRef::nil(), "TargetTexture", &mut nil_table);
    assert_eq!(nil_table.get("TargetTexture").and_then(Value::as_str), Some(""));
    assert_eq!(
        RenderTextureAssetField::decode_group("Camera", "TargetTexture", &nil_table).unwrap(),
        TextureRef::nil()
    );

    let runtime_rt = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(42));
    let mut rt_table = Table::new();
    RenderTextureAssetField::encode_group(&runtime_rt, "TargetTexture", &mut rt_table);
    assert_eq!(rt_table.get("TargetTexture").and_then(Value::as_str), Some(""));
    assert_eq!(
        RenderTextureAssetField::decode_group("Camera", "TargetTexture", &rt_table).unwrap(),
        TextureRef::nil()
    );
}

#[test]
fn resolve_camera_target_answers_frame_render_texture_or_not_ready() {
    let mut app = App::new();
    register_render_texture_assets::<Lens>(&mut app);
    let world = &mut app.world;

    assert_eq!(
        resolve_camera_target(world, TextureRef::nil()),
        CameraTargetTexture::Frame
    );

    let rgba_handle = world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(32, 32, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let rgba_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(rgba_handle.value()));
    assert_eq!(
        resolve_camera_target(world, rgba_ref),
        CameraTargetTexture::RuntimeRenderTexture(rgba_handle.value())
    );

    let r32_handle = world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(32, 32, TextureFormat::R32Float)
        .unwrap();
    let r32_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(r32_handle.value()));
    assert_eq!(
        check_camera_target_texture_in_world(world, r32_ref),
        Err(TargetTextureError::UnsupportedFormat)
    );
    assert_eq!(resolve_camera_target(world, r32_ref), CameraTargetTexture::NotReady);

    let asset_tex = texture_ref_from_parts(TextureRefParts::Texture(AssetId::from_stable_name("img")));
    let runtime_tex = texture_ref_from_parts(TextureRefParts::RuntimeTexture(99));
    assert_eq!(
        check_camera_target_texture(asset_tex),
        Err(TargetTextureError::UnsupportedKind(TextureKind::Texture))
    );
    assert_eq!(
        check_camera_target_texture(runtime_tex),
        Err(TargetTextureError::UnsupportedKind(TextureKind::RuntimeTexture))
    );
    assert_eq!(resolve_camera_target(world, asset_tex), CameraTargetTexture::NotReady);
    assert_eq!(resolve_camera_target(world, runtime_tex), CameraTargetTexture::NotReady);

    let pending_id = AssetId::from_stable_name("pending-rt-asset");
    let pending_ref = TextureRef::from(AssetRef::<RenderTexture>::new(pending_id));
    assert_eq!(resolve_camera_target(world, pending_ref), CameraTargetTexture::NotReady);

    let loaded_id = AssetId::from_stable_name("loaded-rt-asset");
    let bytes = encoded_render_texture_asset(64, 48, 0);
    let _loaded = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTexture>(loaded_id, &bytes);
    let loaded_ref = TextureRef::from(AssetRef::<RenderTexture>::new(loaded_id));
    assert_eq!(resolve_camera_target(world, loaded_ref), CameraTargetTexture::NotReady);
    let resolved_bits = resolve_target(world, loaded_id).expect("loaded asset resolves");
    assert_eq!(
        resolve_camera_target(world, loaded_ref),
        CameraTargetTexture::RuntimeRenderTexture(resolved_bits)
    );
}

struct Lens {
    target: TextureRef,
}

impl Component for Lens {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Lens"
    }
}

impl RenderTextureCamera for Lens {
    fn target_texture(&self) -> TextureRef {
        self.target
    }
}

#[test]
fn only_active_cameras_drawing_into_a_ready_render_texture_report_their_target() {
    let mut app = App::new();
    register_render_texture_assets::<Lens>(&mut app);
    let world = &mut app.world;
    world.register_component::<Lens>(Lens::name());
    let window = world.spawn();
    world.add_component(
        window,
        Lens {
            target: TextureRef::nil(),
        },
    );
    let drawing = world.spawn();
    world.add_component(
        drawing,
        Lens {
            target: texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(7)),
        },
    );
    let unready = world.spawn();
    world.add_component(
        unready,
        Lens {
            target: TextureRef::from(AssetRef::<RenderTexture>::new(AssetId::from_stable_name(
                "unready-lens",
            ))),
        },
    );
    let inactive = world.spawn();
    world.add_component(
        inactive,
        Lens {
            target: texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(9)),
        },
    );
    world.set_active(inactive, false);

    let mut targets = HashMap::from([(window, 3)]);
    crate::collect_camera_target_textures(world, &mut targets);

    assert_eq!(targets, HashMap::from([(drawing, 7)]));
}

#[test]
fn target_set_in_update_resolves_in_the_same_frame_and_idle_frames_do_not_stamp_camera() {
    let mut app = App::new();
    register_render_texture_assets::<Lens>(&mut app);
    app.world.register_component::<Lens>(Lens::name());

    let asset_id = AssetId::from_stable_name("update-frame-target");
    let bytes = encoded_render_texture_asset(80, 40, 0);
    let _loaded = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTexture>(asset_id, &bytes);
    let asset_ref = TextureRef::from(AssetRef::<RenderTexture>::new(asset_id));

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Lens {
            target: TextureRef::nil(),
        },
    );

    #[derive(Default)]
    struct FrameState {
        assigned: bool,
        seen_in_render: Option<CameraTargetTexture>,
    }
    impl Resource for FrameState {}

    app.add_resource(FrameState::default());
    app.schedule
        .add_exclusive_system(Phase::Update, move |world: &mut World| {
            if !world.resource::<FrameState>().assigned {
                world.resource_mut::<FrameState>().assigned = true;
                world.get_component_mut::<Lens>(entity).unwrap().target = asset_ref;
            }
        });
    app.schedule
        .add_exclusive_system(Phase::Render, move |world: &mut World| {
            let target = world.get_component::<Lens>(entity).unwrap().target_texture();
            let resolved = resolve_camera_target(world, target);
            world.resource_mut::<FrameState>().seen_in_render = Some(resolved);
        });

    // Frame 1: target set during Update must already be resolved by Render of the same frame.
    app.update();
    let seen = app.world.resource::<FrameState>().seen_in_render;
    let Some(CameraTargetTexture::RuntimeRenderTexture(bits)) = seen else {
        panic!("target assigned in Update must resolve to RenderTexture in the same frame, got {seen:?}");
    };
    let handle = acacia_rhi::Handle::<RuntimeRenderTextureEntry>::from_bits(bits).unwrap();
    let registry = app.world.resource::<RuntimeRenderTextureRegistry>();
    let entry = registry.get(handle).unwrap();
    assert_eq!((entry.width, entry.height), (80, 40));
    drop(registry);

    // Subsequent idle frames must not mark the camera component as changed.
    let settled = app.world.change_cursor();

    app.update();
    app.update();

    let after = app.world.change_read(&ChangeReader::from_cursor(settled));
    let change = app
        .world
        .component_change_by_id(entity, acacia_core::ComponentTypeId::of::<Lens>(), after)
        .unwrap();
    assert!(!change.changed, "idle frames must not mark Lens camera changed");
}
