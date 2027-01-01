use acacia_core::Color;
use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenPreview, TweenTarget};
use acacia_tweening_editor::tween_preview::bindings::resolve_bindings;
use acacia_tweening_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};
use acacia_value::ValueShape;

fn binding(name: &str, target: TweenPreviewTarget) -> TweenPreviewBinding {
    TweenPreviewBinding {
        name: name.into(),
        node_id: "node".into(),
        target,
    }
}
fn scalar(name: &str, end: f32) -> TweenClip {
    TweenClip::to(TweenTarget::named(name).unwrap(), end, 1., Default::default()).unwrap()
}

#[test]
fn camera_and_renderer_material_preview_restore_the_same_native_fields() {
    crate::initialize_editor_registry();
    use acacia_core::MaterialPipelineKind;
    use acacia_render3d::engine::{
        MaterialBindingLayouts, MaterialOverrideValue, MaterialOverridesState, install_material_overrides,
    };
    use acacia_render3d::{
        BillboardRenderer, Camera3D, Decal, MaterialId, MaterialOverrides, MaterialPropertyKey, MeshRenderer,
        ProjectionType, pbr_material_keys,
    };
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    install_material_overrides(&mut world);
    let node = world.spawn();
    let material = MaterialId(acacia_core::AssetId::new());
    world
        .resource_mut::<MaterialBindingLayouts>()
        .publish_builtin(material, MaterialPipelineKind::Pbr, |key, _| {
            if key == pbr_material_keys::ROUGHNESS {
                [0.8f32.to_bits(), 0, 0, 0]
            } else if key == pbr_material_keys::BASE_COLOR {
                [1f32.to_bits(); 4]
            } else {
                [0; 4]
            }
        });
    let camera = Camera3D::default();
    let original = camera.projection_type();
    world.add_component(node, camera);
    world.insert(node, MeshRenderer::default().with_material(material.into()));
    let bindings = resolve_bindings(
        &world,
        &[
            binding("fov", TweenPreviewTarget::CameraFieldOfView),
            binding(
                "roughness",
                TweenPreviewTarget::Material {
                    parameter: "roughness".into(),
                    kind: ValueShape::Float,
                },
            ),
            binding(
                "color",
                TweenPreviewTarget::Material {
                    parameter: "base_color".into(),
                    kind: ValueShape::Color,
                },
            ),
            binding(
                "hdr",
                TweenPreviewTarget::Material {
                    parameter: "emissive_color".into(),
                    kind: ValueShape::Vec4,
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
                Color::BLACK,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::named("hdr").unwrap(),
                acacia_core::Vector4::new(4., 6., 8., 1.),
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    let drawn = |world: &World, name: &str| {
        let overrides = world.get_component::<MaterialOverrides>(node)?;
        match MaterialOverridesState::of(&overrides).value(MaterialPropertyKey::new(name))? {
            MaterialOverrideValue::Uniform { words, .. } => Some(words.map(f32::from_bits)),
            MaterialOverrideValue::Texture(_) => None,
        }
    };
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
        preview.seek(1.).unwrap();
        let camera = preview.world().get_component::<Camera3D>(node).unwrap();
        assert!(
            matches!(camera.projection_type(), ProjectionType::Perspective { .. }),
            "perspective"
        );
        assert_eq!(camera.lens().field_of_view, 0.5);
        drop(camera);
        assert_eq!(drawn(preview.world(), "base_color"), Some([0., 0., 0., 1.]));
        assert_eq!(drawn(preview.world(), "emissive_color"), Some([4., 6., 8., 0.]));
        assert_eq!(drawn(preview.world(), "roughness"), Some([0.2, 0., 0., 0.]));
    }
    assert_eq!(
        world.get_component::<Camera3D>(node).unwrap().projection_type(),
        original
    );
    for name in ["base_color", "emissive_color", "roughness"] {
        assert_eq!(drawn(&world, name), None);
    }
    assert_eq!(
        world
            .resource::<MaterialBindingLayouts>()
            .material_value(material, pbr_material_keys::ROUGHNESS),
        Some([0.8f32.to_bits(), 0, 0, 0])
    );
    world.remove_component::<MeshRenderer>(node);
    let bindings = resolve_bindings(
        &world,
        &[binding(
            "roughness",
            TweenPreviewTarget::Material {
                parameter: "roughness".into(),
                kind: ValueShape::Float,
            },
        )],
        |_| Some(node),
    )
    .unwrap();
    assert!(TweenPreview::begin(&mut world, &scalar("roughness", 0.2), &bindings).is_err());
}
