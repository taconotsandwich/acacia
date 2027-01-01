// ---------------------------------------------------------------------------
// Shape sampling
// ---------------------------------------------------------------------------

use std::f32::consts::{FRAC_PI_2, TAU};

use glam::{Vec2, Vec3};

use crate::effect::{EmitFrom, EmitterShapeDesc, ShapeOptions};

fn plain(desc: EmitterShapeDesc) -> CompiledShape {
    CompiledShape::compile(&desc, &ShapeOptions::default())
}

fn with_options(desc: EmitterShapeDesc, options: &ShapeOptions) -> CompiledShape {
    CompiledShape::compile(&desc, options)
}

/// One particle's random source for every spawn index of a fixed emitter.
fn draws(count: u32) -> impl Iterator<Item = ParticleRandom> {
    (0..count).map(|index| ParticleRandom::new(particle_seed(0x5eed, index)))
}

fn is_unit3(v: Vec3) -> bool {
    (v.length() - 1.0).abs() < 1e-4
}

fn is_unit2(v: Vec2) -> bool {
    (v.length() - 1.0).abs() < 1e-4
}

#[test]
fn point_spawns_at_the_origin_with_a_unit_direction() {
    let shape = plain(EmitterShapeDesc::Point);
    for random in draws(200) {
        let (position, direction) = shape.sample_3d(random, None);
        assert_eq!(position, Vec3::ZERO);
        assert!(is_unit3(direction));
        let (position, direction) = shape.sample_2d(random);
        assert_eq!(position, Vec2::ZERO);
        assert!(is_unit2(direction));
    }
}

#[test]
fn a_mesh_shape_without_data_spawns_like_a_point() {
    let shape = plain(EmitterShapeDesc::MeshSurface {
        mesh: crate::effect::MeshRef::new(AssetId::new()),
    });
    assert!(shape.mesh.is_some());
    for random in draws(100) {
        let (position, direction) = shape.sample_3d(random, None);
        assert_eq!(position, Vec3::ZERO);
        assert!(is_unit3(direction));
    }
}

#[test]
fn spheres_fill_their_volume_or_their_shell() {
    let volume = plain(EmitterShapeDesc::Sphere { radius: 2.0 });
    let mut inside = false;
    for random in draws(1000) {
        let (position, direction) = volume.sample_3d(random, None);
        assert!(position.length() <= 2.0 + 1e-4);
        assert!(is_unit3(direction));
        inside |= position.length() < 1.9;
    }
    assert!(inside, "a volume sphere spawns inside");

    let options = ShapeOptions {
        emit_from: EmitFrom::Shell,
        ..Default::default()
    };
    let shell = with_options(EmitterShapeDesc::Sphere { radius: 2.0 }, &options);
    for random in draws(500) {
        let (position, _) = shell.sample_3d(random, None);
        assert!((position.length() - 2.0).abs() < 1e-4);
    }
}

#[test]
fn hemispheres_stay_in_the_upper_half() {
    let shape = plain(EmitterShapeDesc::Hemisphere { radius: 2.0 });
    for random in draws(1000) {
        let (position, direction) = shape.sample_3d(random, None);
        assert!(position.y >= -1e-5, "{position}");
        assert!(position.length() <= 2.0 + 1e-4);
        assert!(is_unit3(direction));
    }
}

#[test]
fn cone_directions_stay_within_the_half_angle() {
    for angle in [0.05, 0.5, 1.2, FRAC_PI_2] {
        let shape = plain(EmitterShapeDesc::Cone { angle, radius: 1.0 });
        let cos_angle = angle.cos();
        for random in draws(500) {
            let (position, direction) = shape.sample_3d(random, None);
            assert!(position.y.abs() < 1e-6, "spawns on the base disk");
            assert!(Vec2::new(position.x, position.z).length() <= 1.0 + 1e-4);
            assert!(direction.dot(Vec3::Y) >= cos_angle - 1e-4);
            assert!(is_unit3(direction));
        }
    }
}

#[test]
fn an_arc_limits_cone_and_circle_spawns_to_its_sector() {
    let options = ShapeOptions {
        arc: FRAC_PI_2,
        ..Default::default()
    };
    let cone = with_options(
        EmitterShapeDesc::Cone {
            angle: 0.3,
            radius: 1.0,
        },
        &options,
    );
    let circle = with_options(EmitterShapeDesc::Circle { radius: 1.0 }, &options);
    for random in draws(500) {
        let (position, _) = cone.sample_3d(random, None);
        assert!(position.x >= -1e-5 && position.z >= -1e-5, "{position}");
        let (position, _) = circle.sample_2d(random);
        assert!(position.x >= -1e-5 && position.y >= -1e-5, "{position}");
    }
}

#[test]
fn boxes_spawn_inside_on_faces_or_on_edges() {
    let half = Vec3::new(1.0, 2.0, 3.0);
    let within = |p: Vec3| p.abs().cmple(half + 1e-5).all();
    let volume = plain(EmitterShapeDesc::Box { half_extents: half.to_script() });
    for random in draws(1000) {
        let (position, direction) = volume.sample_3d(random, None);
        assert!(within(position));
        assert!(is_unit3(direction));
    }

    let mut options = ShapeOptions {
        emit_from: EmitFrom::Shell,
        ..Default::default()
    };
    let shell = with_options(EmitterShapeDesc::Box { half_extents: half.to_script() }, &options);
    for random in draws(1000) {
        let (position, direction) = shell.sample_3d(random, None);
        assert!(within(position));
        // Pinned to the face the outward normal names.
        let axis = direction.abs().max_position();
        assert!((position[axis] - half[axis] * direction[axis]).abs() < 1e-5);
    }

    options.emit_from = EmitFrom::Edge;
    let edges = with_options(EmitterShapeDesc::Box { half_extents: half.to_script() }, &options);
    for random in draws(1000) {
        let (position, _) = edges.sample_3d(random, None);
        let pinned = (0..3)
            .filter(|axis| (position[*axis].abs() - half[*axis]).abs() < 1e-5)
            .count();
        assert!(pinned >= 2, "{position}");
    }
}

#[test]
fn two_d_shapes_spawn_in_the_plane() {
    let edge = plain(EmitterShapeDesc::Edge { length: 4.0 });
    let circle = plain(EmitterShapeDesc::Circle { radius: 3.0 });
    let rectangle = plain(EmitterShapeDesc::Rectangle {
        half_extents: Vector2::new(3.0, 5.0),
    });
    for random in draws(1000) {
        let (position, direction) = edge.sample_2d(random);
        assert_eq!(position.y, 0.0);
        assert!((-2.0..=2.0).contains(&position.x));
        assert_eq!(direction, Vec2::Y);

        let (position, direction) = circle.sample_2d(random);
        assert!(position.length() <= 3.0 + 1e-4);
        assert!(is_unit2(direction));

        let (position, direction) = rectangle.sample_2d(random);
        assert!(position.x.abs() <= 3.0 + 1e-5 && position.y.abs() <= 5.0 + 1e-5);
        assert!(is_unit2(direction));
    }

    let options = ShapeOptions {
        emit_from: EmitFrom::Shell,
        ..Default::default()
    };
    let outline = with_options(
        EmitterShapeDesc::Rectangle {
            half_extents: Vector2::new(3.0, 5.0),
        },
        &options,
    );
    for random in draws(500) {
        let (position, _) = outline.sample_2d(random);
        let on_side =
            (position.x.abs() - 3.0).abs() < 1e-5 || (position.y.abs() - 5.0).abs() < 1e-5;
        assert!(on_side, "{position}");
    }
}

#[test]
fn placement_options_move_scale_and_turn_the_shape() {
    let options = ShapeOptions {
        offset: Vector3::new(0.0, 10.0, 0.0),
        scale: Vector3::splat(2.0),
        rotation: Vector3::new(0.0, 0.0, FRAC_PI_2),
        ..Default::default()
    };
    let shape = with_options(EmitterShapeDesc::Sphere { radius: 1.0 }, &options);
    assert!(!shape.is_plain());
    for random in draws(500) {
        let (position, direction) = shape.sample_3d(random, None);
        assert!((position - options.offset.to_glam()).length() <= 2.0 + 1e-4);
        assert!(is_unit3(direction));
    }

    // A quarter turn about Z sends the 2D edge's +Y direction to -X.
    let edge = with_options(EmitterShapeDesc::Edge { length: 1.0 }, &options);
    for random in draws(50) {
        let (position, direction) = edge.sample_2d(random);
        assert!((direction - Vec2::NEG_X).length() < 1e-5, "{direction}");
        assert!((position.y - 10.0).abs() <= 1.0 + 1e-4);
    }
}

#[test]
fn direction_blending_keeps_unit_directions() {
    let options = ShapeOptions {
        randomize_direction: 1.0,
        ..Default::default()
    };
    let random_dirs = with_options(
        EmitterShapeDesc::Cone {
            angle: 0.0,
            radius: 0.0,
        },
        &options,
    );
    let mut downward = false;
    for random in draws(500) {
        let (_, direction) = random_dirs.sample_3d(random, None);
        assert!(is_unit3(direction));
        downward |= direction.y < 0.0;
    }
    assert!(downward, "full randomization leaves the cone");

    let options = ShapeOptions {
        spherize_direction: 1.0,
        ..Default::default()
    };
    let spherized = with_options(
        EmitterShapeDesc::Box {
            half_extents: Vector3::ONE,
        },
        &options,
    );
    for random in draws(500) {
        let (position, direction) = spherized.sample_3d(random, None);
        if position.length() > 1e-3 {
            assert!((direction - position.normalize()).length() < 1e-4);
        }
    }
}

#[test]
fn shape_draws_are_a_pure_function_of_the_particle_seed() {
    let shape = plain(EmitterShapeDesc::Sphere { radius: 1.0 });
    let random = ParticleRandom::new(particle_seed(9, 4));
    assert_eq!(shape.sample_3d(random, None), shape.sample_3d(random, None));
    let options = ShapeOptions {
        arc: TAU,
        ..Default::default()
    };
    let arc = with_options(EmitterShapeDesc::Circle { radius: 1.0 }, &options);
    assert!(arc.is_plain(), "a full arc is the plain shape");
}

#[test]
fn rotation_only_and_scale_only_options_mark_shape_as_placed() {
    let rotated = with_options(
        EmitterShapeDesc::Edge { length: 1.0 },
        &ShapeOptions {
            rotation: Vector3::new(0.0, 0.0, FRAC_PI_2),
            ..Default::default()
        },
    );
    assert!(!rotated.is_plain());
    let (_, direction) = rotated.sample_2d(ParticleRandom::new(1));
    assert!((direction - Vec2::NEG_X).length() < 1e-5, "{direction}");

    let scaled = with_options(
        EmitterShapeDesc::Sphere { radius: 1.0 },
        &ShapeOptions {
            emit_from: EmitFrom::Shell,
            scale: Vector3::splat(2.0),
            ..Default::default()
        },
    );
    assert!(!scaled.is_plain());
    let (position, _) = scaled.sample_3d(ParticleRandom::new(1), None);
    assert!((position.length() - 2.0).abs() < 1e-4, "{position}");
}

#[test]
fn zero_randomize_direction_preserves_degenerate_mesh_direction() {
    #[derive(Debug)]
    struct DegenerateMesh;
    impl crate::mesh_source::SurfaceSamples for DegenerateMesh {
        fn sample(&self, _: [f32; 3]) -> (Vector3, Vector3) {
            (Vector3::ZERO, Vector3::ZERO)
        }
        fn gpu_triangles(&self) -> Vec<crate::mesh_source::MeshTriangleGpu> {
            Vec::new()
        }
    }

    let shape = with_options(
        EmitterShapeDesc::MeshSurface {
            mesh: crate::effect::MeshRef::new(AssetId::new()),
        },
        &ShapeOptions {
            offset: Vector3::UNIT_X,
            randomize_direction: 0.0,
            ..Default::default()
        },
    );
    let (position, direction) = shape.sample_3d(ParticleRandom::new(7), Some(&DegenerateMesh));
    assert_eq!(position, Vec3::X);
    assert_eq!(direction, Vec3::ZERO);
}

#[test]
fn randomized_point_direction_matches_randomize_channel() {
    let shape = with_options(
        EmitterShapeDesc::Point,
        &ShapeOptions {
            randomize_direction: 0.5,
            ..Default::default()
        },
    );
    let random = ParticleRandom::new(particle_seed(0x5eed, 0));
    let base = random.unit_sphere(0x41, 0x42);
    let other = random.unit_sphere(channel::RANDOMIZE_DIRECTION, channel::RANDOMIZE_DIRECTION + 1);
    let expected = base.lerp(other, 0.5).to_glam().normalize_or(other.to_glam());
    let (position, direction) = shape.sample_3d(random, None);
    assert_eq!(position, Vec3::ZERO);
    assert_eq!(direction, expected);
}

#[test]
fn rectangle_samples_both_positive_and_negative_coordinates() {
    let shape = plain(EmitterShapeDesc::Rectangle {
        half_extents: Vector2::new(3.0, 5.0),
    });
    let mut neg_x = false;
    let mut neg_y = false;
    for random in draws(200) {
        let (position, _) = shape.sample_2d(random);
        neg_x |= position.x < 0.0;
        neg_y |= position.y < 0.0;
    }
    assert!(neg_x && neg_y, "neg_x={neg_x} neg_y={neg_y}");
}

#[test]
fn cone_arc_limits_spawn_directions_to_its_sector() {
    let cone = with_options(
        EmitterShapeDesc::Cone {
            angle: 0.3,
            radius: 1.0,
        },
        &ShapeOptions {
            arc: FRAC_PI_2,
            ..Default::default()
        },
    );
    for random in draws(500) {
        let (_, direction) = cone.sample_3d(random, None);
        assert!(direction.x >= -1e-5 && direction.z >= -1e-5, "{direction}");
    }
}
