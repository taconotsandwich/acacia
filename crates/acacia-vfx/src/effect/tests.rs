use super::*;
use crate::curve::CurveKey;

#[test]
fn shape_desc_to_shape_3d_maps_3d_variants() {
    assert_eq!(EmitterShapeDesc::Point.to_shape_3d(), EmitterShape3D::Point);
    assert_eq!(
        EmitterShapeDesc::Sphere { radius: 2.0 }.to_shape_3d(),
        EmitterShape3D::Sphere { radius: 2.0 }
    );
    assert_eq!(
        EmitterShapeDesc::Hemisphere { radius: 1.5 }.to_shape_3d(),
        EmitterShape3D::Hemisphere { radius: 1.5 }
    );
    assert_eq!(
        EmitterShapeDesc::Cone {
            angle: 0.5,
            radius: 0.3,
            length: 2.0,
        }
        .to_shape_3d(),
        EmitterShape3D::Cone {
            angle: 0.5,
            radius: 0.3,
            length: 2.0,
        }
    );
    assert_eq!(
        EmitterShapeDesc::Box {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        }
        .to_shape_3d(),
        EmitterShape3D::Box {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        }
    );
}

#[test]
fn shape_desc_mesh_surface_preserves_asset_id() {
    let id = AssetId::new();
    let shape = EmitterShapeDesc::MeshSurface {
        mesh: AssetRef::new(id),
    }
    .to_shape_3d();
    match shape {
        EmitterShape3D::MeshSurface { mesh } => assert_eq!(mesh.id(), id),
        other => panic!("expected MeshSurface, got {other:?}"),
    }
}

#[test]
fn shape_desc_2d_only_variants_fall_back_to_point_in_3d() {
    assert_eq!(
        EmitterShapeDesc::Circle { radius: 1.0 }.to_shape_3d(),
        EmitterShape3D::Point
    );
    assert_eq!(
        EmitterShapeDesc::Edge { length: 1.0 }.to_shape_3d(),
        EmitterShape3D::Point
    );
    assert_eq!(
        EmitterShapeDesc::Rectangle {
            half_extents: Vec2::ONE,
        }
        .to_shape_3d(),
        EmitterShape3D::Point
    );
}

#[test]
fn shape_desc_to_shape_2d_maps_2d_variants() {
    assert_eq!(EmitterShapeDesc::Point.to_shape_2d(), EmitterShape2D::Point);
    assert_eq!(
        EmitterShapeDesc::Circle { radius: 2.0 }.to_shape_2d(),
        EmitterShape2D::Circle { radius: 2.0 }
    );
    assert_eq!(
        EmitterShapeDesc::Edge { length: 3.0 }.to_shape_2d(),
        EmitterShape2D::Edge { length: 3.0 }
    );
    assert_eq!(
        EmitterShapeDesc::Rectangle {
            half_extents: Vec2::new(1.0, 2.0),
        }
        .to_shape_2d(),
        EmitterShape2D::Rectangle {
            half_extents: Vec2::new(1.0, 2.0),
        }
    );
}

#[test]
fn shape_desc_3d_only_variants_fall_back_to_point_in_2d() {
    assert_eq!(
        EmitterShapeDesc::Sphere { radius: 1.0 }.to_shape_2d(),
        EmitterShape2D::Point
    );
    assert_eq!(
        EmitterShapeDesc::Hemisphere { radius: 1.0 }.to_shape_2d(),
        EmitterShape2D::Point
    );
    assert_eq!(
        EmitterShapeDesc::Cone {
            angle: 0.5,
            radius: 1.0,
            length: 1.0,
        }
        .to_shape_2d(),
        EmitterShape2D::Point
    );
    assert_eq!(
        EmitterShapeDesc::Box {
            half_extents: Vec3::ONE,
        }
        .to_shape_2d(),
        EmitterShape2D::Point
    );
    assert_eq!(
        EmitterShapeDesc::MeshSurface {
            mesh: AssetRef::new(AssetId::new()),
        }
        .to_shape_2d(),
        EmitterShape2D::Point
    );
}

#[test]
fn modifier_desc_gravity_projects_to_3d_and_2d() {
    let desc = ModifierDesc::Gravity {
        acceleration: Vec3::new(0.0, -9.81, 1.0),
    };
    assert_eq!(
        desc.to_modifier::<Vec3>(),
        Modifier::Gravity {
            acceleration: Vec3::new(0.0, -9.81, 1.0),
        }
    );
    // 2D drops the z component.
    assert_eq!(
        desc.to_modifier::<Vec2>(),
        Modifier::Gravity {
            acceleration: Vec2::new(0.0, -9.81),
        }
    );
}

#[test]
fn modifier_desc_force_curve_projects_keys() {
    let desc = ModifierDesc::ForceOverLifetime {
        curve: Curve::from_keys(vec![
            CurveKey::new(0.0, Vec3::new(1.0, 2.0, 3.0)),
            CurveKey::new(1.0, Vec3::new(4.0, 5.0, 6.0)),
        ]),
    };
    let m3 = desc.to_modifier::<Vec3>();
    match m3 {
        Modifier::ForceOverLifetime { curve } => {
            assert_eq!(curve.keys()[0].value, Vec3::new(1.0, 2.0, 3.0));
            assert_eq!(curve.keys()[1].value, Vec3::new(4.0, 5.0, 6.0));
        }
        other => panic!("expected ForceOverLifetime, got {other:?}"),
    }
    let m2 = desc.to_modifier::<Vec2>();
    match m2 {
        Modifier::ForceOverLifetime { curve } => {
            assert_eq!(curve.keys()[0].value, Vec2::new(1.0, 2.0));
            assert_eq!(curve.keys()[1].value, Vec2::new(4.0, 5.0));
        }
        other => panic!("expected ForceOverLifetime, got {other:?}"),
    }
}

#[test]
fn modifier_desc_scalar_and_enum_variants_map() {
    assert_eq!(
        ModifierDesc::LinearDrag { drag: 0.5 }.to_modifier::<Vec3>(),
        Modifier::LinearDrag { drag: 0.5 }
    );
    assert_eq!(
        ModifierDesc::InheritVelocity {
            factor: 0.25,
            mode: InheritModeDesc::Current,
        }
        .to_modifier::<Vec2>(),
        Modifier::InheritVelocity {
            factor: 0.25,
            mode: InheritMode::Current,
        }
    );
}

#[test]
fn modifier_desc_color_over_lifetime_preserves_gradient() {
    let desc = ModifierDesc::ColorOverLifetime {
        gradient: Gradient::from_keys(vec![
            CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
            CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 0.0)),
        ]),
    };
    match desc.to_modifier::<Vec3>() {
        Modifier::ColorOverLifetime { gradient } => {
            assert_eq!(gradient.keys().len(), 2);
            assert_eq!(gradient.keys()[0].value, Vec4::new(1.0, 0.0, 0.0, 1.0));
        }
        other => panic!("expected ColorOverLifetime, got {other:?}"),
    }
}

#[test]
fn effect_modifiers_3d_and_2d_accessors() {
    let effect = ParticleEffect {
        modifiers: vec![
            ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            },
            ModifierDesc::LinearDrag { drag: 0.1 },
        ],
        ..Default::default()
    };
    let m3 = effect.modifiers_3d();
    let m2 = effect.modifiers_2d();
    assert_eq!(m3.len(), 2);
    assert_eq!(m2.len(), 2);
    assert_eq!(
        m3[0],
        Modifier::Gravity {
            acceleration: Vec3::new(0.0, -9.81, 0.0),
        }
    );
    assert_eq!(
        m2[0],
        Modifier::Gravity {
            acceleration: Vec2::new(0.0, -9.81),
        }
    );
}

#[test]
fn particle_effect_default_is_sane() {
    let effect = ParticleEffect::default();
    assert_eq!(effect.shape, EmitterShapeDesc::Point);
    assert_eq!(effect.render_mode, RenderMode::Billboard);
    assert_eq!(effect.sorting, SortMode::None);
    assert!(effect.modifiers.is_empty());
    assert!(effect.bursts.is_empty());
    assert!(effect.texture.is_none());
    assert!(effect.sub_emitters.is_empty());
}

#[test]
fn sub_emitter_desc_defaults_to_one_particle_per_firing() {
    // An authored entry may omit `count`; a document that releases nothing
    // would be a silent authoring trap.
    let desc: SubEmitterDesc = toml::from_str(
        r#"
event = "Birth"
effect = "3f1a2b4c-5d6e-4f80-9123-456789abcdef"
"#,
    )
    .expect("sub-emitter entry parses without a count");
    assert_eq!(desc.count, 1);
    assert_eq!(desc.event, SubEmitterEventDesc::Birth);
    assert_eq!(SubEmitterEvent::from(desc.event), SubEmitterEvent::Birth);
    assert_eq!(SubEmitterDesc::default().count, 1);
}

fn sample_effect() -> ParticleEffect {
    ParticleEffect {
        spawn_rate: 100.0,
        speed_range: (2.0, 5.0),
        lifetime_range: (1.0, 3.0),
        max_particles: 1000,
        shape: EmitterShapeDesc::Cone {
            angle: std::f32::consts::FRAC_PI_6,
            radius: 0.5,
            length: 2.0,
        },
        modifiers: vec![
            ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            },
            ModifierDesc::LinearDrag { drag: 0.5 },
            ModifierDesc::SizeOverLifetime {
                curve: Curve::from_keys(vec![
                    CurveKey::new(0.0, 0.1),
                    CurveKey::new(0.3, 0.5),
                    CurveKey::new(1.0, 0.2),
                ]),
            },
        ],
        render_mode: RenderMode::Billboard,
        sorting: SortMode::PerEmitter,
        bursts: vec![Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }],
        soft_distance: Some(0.5),
        texture: Some(AssetId::new()),
        #[cfg(feature = "particles3d")]
        mesh: AssetRef::new(AssetId::new()),
        lod: Some(LodConfig {
            near: 20.0,
            far: 50.0,
            factor: 0.5,
        }),
        events: EventConfig {
            death: true,
            collision: true,
        },
        collision: CollisionConfig {
            response: true,
            bounce: 0.4,
            dampen: 0.2,
            lifetime_loss: 0.1,
            layers: 0xFF,
        },
        culling: CullingConfig {
            simulate_off_screen: false,
        },
        sub_emitters: vec![
            SubEmitterDesc {
                event: SubEmitterEventDesc::Collision,
                effect: AssetRef::new(AssetId::new()),
                count: 4,
            },
            SubEmitterDesc {
                event: SubEmitterEventDesc::Death,
                effect: AssetRef::new(AssetId::new()),
                count: 1,
            },
        ],
    }
}

#[test]
fn particle_effect_toml_round_trip() {
    let effect = sample_effect();
    let serialized = toml::to_string(&effect).expect("serialize to TOML");
    let parsed: ParticleEffect = toml::from_str(&serialized).expect("deserialize from TOML");
    assert_eq!(parsed, effect);
}

#[test]
fn particle_effect_json_round_trip() {
    let effect = sample_effect();
    let serialized = serde_json::to_string(&effect).expect("serialize to JSON");
    let parsed: ParticleEffect = serde_json::from_str(&serialized).expect("deserialize from JSON");
    assert_eq!(parsed, effect);
}

#[test]
fn effect_without_a_collision_block_loads_with_response_disabled() {
    // Authored data written before collision response existed names no
    // `collision` table at all: it must load with the response off (particles
    // pass through geometry exactly as they did) and every layer masked in.
    let toml = r#"
spawn_rate = 10.0
speed_range = [1.0, 2.0]
lifetime_range = [1.0, 2.0]
max_particles = 32
"#;
    let effect: ParticleEffect = toml::from_str(toml).expect("deserialize");
    assert!(!effect.collision.response);
    assert_eq!(effect.collision, CollisionConfig::default());
}

#[test]
fn effect_collision_response_is_authored_per_field() {
    let toml = r#"
spawn_rate = 10.0
speed_range = [1.0, 2.0]
lifetime_range = [1.0, 2.0]
max_particles = 32

[collision]
response = true
bounce = 0.5
dampen = 0.25
"#;
    let effect: ParticleEffect = toml::from_str(toml).expect("deserialize");
    assert!(effect.collision.response);
    assert_eq!(effect.collision.bounce, 0.5);
    assert_eq!(effect.collision.dampen, 0.25);
    assert_eq!(effect.collision.lifetime_loss, 0.0);
    assert_eq!(effect.collision.layers, u32::MAX);
}
