use super::*;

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
        let bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
            ("width".into(), Value::Integer(width)),
            ("height".into(), Value::Integer(height)),
            ("format".into(), Value::Integer(format)),
        ])))
        .unwrap();
        let mut context = LoadContext::new(AssetId::NIL);
        assert_eq!(RenderTextureAssetLoader.load(&bytes, &mut context).is_ok(), valid);
    }
}

#[test]
fn a_render_texture_field_describes_one_render_texture_asset_reference() {
    let render_texture = acacia_api_desc::FieldType::AssetRef {
        asset_type: Some(acacia_api_desc::DescriptorRef::new(
            acacia_api_desc::DescriptorKey::new("RenderTextureAsset").unwrap(),
        )),
    };
    let fields = RenderTextureAssetField::group_fields("targetTexture", "Target Texture");
    let described: Vec<(&str, &acacia_api_desc::FieldType)> =
        fields.iter().map(|field| (field.name.as_str(), &field.ty)).collect();
    assert_eq!(described, [("targetTexture", &render_texture)]);
}

struct Lens {
    target: u64,
}

impl Component for Lens {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Lens"
    }
}

impl RenderTextureCamera for Lens {
    fn target_texture(&self) -> u64 {
        self.target
    }

    fn set_target_texture(&mut self, handle: u64) {
        self.target = handle;
    }
}

#[test]
fn only_active_cameras_drawing_into_a_render_texture_report_their_target() {
    let mut app = App::new();
    register_render_texture_assets::<Lens>(&mut app);
    let world = &mut app.world;
    world.register_component::<Lens>(Lens::name());
    let window = world.spawn();
    world.add_component(window, Lens { target: 0 });
    let drawing = world.spawn();
    world.add_component(drawing, Lens { target: 7 });
    let inactive = world.spawn();
    world.add_component(inactive, Lens { target: 9 });
    world.set_active(inactive, false);

    let mut targets = HashMap::from([(window, 3)]);
    crate::collect_camera_target_textures(world, &mut targets);

    assert_eq!(targets, HashMap::from([(drawing, 7)]));
}

#[test]
fn with_render_texture_asset_registers_target_binding_with_its_type_name() {
    let mut app = App::new();
    register_render_texture_assets::<Lens>(&mut app);
    app.world.register_component::<Lens>(Lens::name());
    let base = NodeComponentDescriptor::new(
        Lens::name(),
        acacia_ecs::ComponentTypeId::of::<Lens>(),
        Arc::new(|world, entity, _| {
            world.add_component(entity, Lens { target: 0 });
            Ok(())
        }),
        Vec::new(),
    );
    let wrapped = with_render_texture_asset::<Lens>(base, "targetTexture");
    let entity = app.world.spawn();
    (wrapped.deserialize_fn)(&mut app.world, entity, &Value::Table(Table::new())).unwrap();

    let binding_info = app
        .world
        .component_registry()
        .get(acacia_ecs::ComponentTypeId::of::<TargetBinding<Lens>>())
        .expect("TargetBinding component registered during camera deserialization");
    assert_eq!(binding_info.name, core::any::type_name::<TargetBinding<Lens>>());
    assert!(render_texture_ready::<Lens>(&app.world, entity));
}
