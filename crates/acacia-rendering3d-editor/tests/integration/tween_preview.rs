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
    use acacia_material::{MaterialStore, PbrMaterial};
    use acacia_render3d::{Camera3D, MaterialId, MeshRenderer, ProjectionType};
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<MeshRenderer>("MeshRenderer");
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
    let original = camera.projection_type;
    world.add_component(node, camera);
    world.add_component(
        node,
        MeshRenderer {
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
        let ProjectionType::Perspective { fov_y, .. } =
            preview.world().get_component::<Camera3D>(node).unwrap().projection_type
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
        assert_eq!(sampled.base_color, acacia_core::Color::BLACK);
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
    assert_eq!(world.get_component::<Camera3D>(node).unwrap().projection_type, original);
    {
        let store = world.get_resource::<MaterialStore>().unwrap();
        let restored = store
            .material(material)
            .unwrap()
            .as_any()
            .downcast_ref::<PbrMaterial>()
            .unwrap();
        assert_eq!(restored.base_color, PbrMaterial::default().base_color);
        assert_eq!(restored.emissive_color, PbrMaterial::default().emissive_color);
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
    world.remove_component::<MeshRenderer>(node);
    assert!(
        resolve_bindings(
            &world,
            &[binding(
                "roughness",
                TweenPreviewTarget::Material {
                    parameter: "roughness".into(),
                    kind: ValueShape::Float
                }
            )],
            |_| Some(node)
        )
        .is_err()
    );
}
