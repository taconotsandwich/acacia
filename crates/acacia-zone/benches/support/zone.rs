use acacia_core::engine::{ToGlam, ToScript};
use acacia_zone::engine::ZoneProfileHandle;
use std::{hint::black_box, time::Duration};

use acacia_core::{AssetId, Entity, SettingOverride, Vector2, Vector3};
use acacia_ecs::{World, WorldTransform2D, WorldTransform3D};
use acacia_loader::Handle;
use glam::{Quat, Vec2, Vec3};

use super::zone_api::{
    self, Zone2D, Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery2D, ZoneQuery3D, ZoneQueryBuffer, ZoneShape2D,
    ZoneShape3D, ZoneSnapshot2D, ZoneSnapshot3D,
    engine::{insert_zone_override, prepare_zones},
};

#[path = "types.rs"]
mod types;
pub use types::{
    AudioSend, BenchBindings, Fog, RenderAtmosphere, RenderBloom, RenderCloudCoverage, RenderColorGrading,
    RenderContactShadow, RenderDepthOfField, RenderExposure, RenderMotionBlur, RenderTonemap, audio_base, base,
    binding, fog, install_basic_world, install_full_world,
};

pub const ZONES: usize = 256;
pub const SPARSE_ZONES: usize = 4096;
pub const REALTIME_BUDGET: Duration = Duration::from_micros(50);

pub const POINTS_3D: [Vec3; 8] = [
    Vec3::new(0.00, 0.5, 0.0),
    Vec3::new(0.25, 0.5, 0.0),
    Vec3::new(0.50, 0.5, 0.0),
    Vec3::new(0.75, 0.5, 0.0),
    Vec3::new(1.00, 0.5, 0.0),
    Vec3::new(1.25, 0.5, 0.0),
    Vec3::new(1.50, 0.5, 0.0),
    Vec3::new(1.75, 0.5, 0.0),
];

pub const POINTS_2D: [Vec2; 8] = [
    Vec2::new(0.00, 0.5),
    Vec2::new(0.25, 0.5),
    Vec2::new(0.50, 0.5),
    Vec2::new(0.75, 0.5),
    Vec2::new(1.00, 0.5),
    Vec2::new(1.25, 0.5),
    Vec2::new(1.50, 0.5),
    Vec2::new(1.75, 0.5),
];

pub fn loaded(profile: ZoneProfile) -> Handle<ZoneProfile> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, profile));
    handle
}

pub fn notched_comb_polygon(scale: f32) -> Vec<Vec2> {
    [
        Vec2::new(-1.2, -0.8),
        Vec2::new(1.2, -0.8),
        Vec2::new(1.2, 0.8),
        Vec2::new(0.7, 0.8),
        Vec2::new(0.7, -0.1),
        Vec2::new(0.2, -0.1),
        Vec2::new(0.2, 0.8),
        Vec2::new(-0.2, 0.8),
        Vec2::new(-0.2, -0.1),
        Vec2::new(-0.7, -0.1),
        Vec2::new(-0.7, 0.8),
        Vec2::new(-1.2, 0.8),
    ]
    .into_iter()
    .map(|p| p * scale)
    .collect()
}

pub fn chamfered_prism_hull(scale: f32) -> Vec<Vec3> {
    let mut points = Vec::with_capacity(16);
    for (ring, (y, r, phase)) in [(-0.8, 0.85, 0.0_f32), (0.8, 0.65, std::f32::consts::FRAC_PI_8)]
        .into_iter()
        .enumerate()
    {
        let _ = ring;
        for step in 0..8 {
            let angle = phase + (step as f32) * std::f32::consts::FRAC_PI_4;
            let (s, c) = angle.sin_cos();
            points.push(Vec3::new(c * r, y, s * r) * scale);
        }
    }
    points
}

fn full_profile(world: &World, b: &BenchBindings, offset: f32, idx: usize) -> ZoneProfile {
    let _ = world;
    let bus = match idx % 4 {
        0 => "reverb_hall",
        1 => "reverb_cave",
        2 => "reverb_room",
        _ => "reverb_outdoor",
    };
    let listener_mask = 1_u32 << (idx % 4);
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &b.fog, fog(offset)).unwrap();
    insert_zone_override(
        &mut profile,
        &b.bloom,
        RenderBloom {
            enabled: SettingOverride::set(idx.is_multiple_of(2)),
            threshold: SettingOverride::set(0.8 + offset),
            intensity: SettingOverride::set(0.4 + offset * 0.5),
            scatter: SettingOverride::set(0.5),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.color_grading,
        RenderColorGrading {
            enabled: SettingOverride::set(true),
            post_exposure: SettingOverride::set(offset - 0.5),
            contrast: SettingOverride::set(1.0 + offset * 0.2),
            saturation: SettingOverride::set(1.0),
            temperature: SettingOverride::set(0.1),
            tint: SettingOverride::set(-0.05),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.tonemap,
        RenderTonemap {
            contrast: SettingOverride::set(1.0 + offset * 0.1),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.dof,
        RenderDepthOfField {
            enabled: SettingOverride::set(idx.is_multiple_of(3)),
            max_blur_radius: SettingOverride::set(4.0 + offset * 2.0),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.motion_blur,
        RenderMotionBlur {
            enabled: SettingOverride::set(false),
            amount: SettingOverride::set(0.25),
            max_blur_radius: SettingOverride::set(8.0),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.contact_shadow,
        RenderContactShadow {
            length: SettingOverride::set(0.5 + offset * 0.5),
            max_distance: SettingOverride::set(12.0),
            thickness: SettingOverride::set(0.15),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.exposure,
        RenderExposure {
            ev100: SettingOverride::set(10.0 + offset * 2.0),
            compensation: SettingOverride::set(0.25),
            min_ev100: SettingOverride::set(-2.0),
            max_ev100: SettingOverride::set(16.0),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.atmosphere,
        RenderAtmosphere {
            enabled: SettingOverride::set(true),
            sea_level: SettingOverride::set(0.0),
            planet_radius: SettingOverride::set(6371.0),
            thickness: SettingOverride::set(60.0),
            haze: SettingOverride::set(1.5 + offset),
            rayleigh: SettingOverride::set(Vector3::new(0.1, 0.2, 0.4)),
            mie: SettingOverride::set(Vector3::splat(0.05)),
            ozone: SettingOverride::set(Vector3::new(0.02, 0.04, 0.01)),
            ground_albedo: SettingOverride::set(Vector3::splat(0.3)),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.clouds,
        RenderCloudCoverage {
            coverage: SettingOverride::set(offset.clamp(0.0, 1.0)),
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &b.audio,
        AudioSend {
            bus: SettingOverride::set(bus.to_owned()),
            level: SettingOverride::set(0.3 + offset * 0.6),
            listener_mask: SettingOverride::set(listener_mask),
            fade_seconds: SettingOverride::set(0.25),
        },
    )
    .unwrap();
    profile
}

/// A profile holding only a fog override at `offset`.
fn fog_profile(world: &World, offset: f32) -> ZoneProfile {
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &binding::<Fog>(world), fog(offset)).unwrap();
    profile
}

/// Every zone reaches all eight evaluation points and blends every parameter.
pub fn crowded_world() -> World {
    let mut world = install_basic_world();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape3D::Global,
            1 => ZoneShape3D::Box {
                size: Vector3::splat(8.0),
            },
            _ => ZoneShape3D::Sphere { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let zone = Zone3D::default()
            .with_shape(shape)
            .with_priority((index * 7 % 13) as i32 - 6)
            .with_blend_distance(4.0)
            .with_weight(0.5 + offset * 0.5)
            .with_profile_handle(loaded(fog_profile(&world, offset)));
        let entity = world.spawn();
        world.add_component(entity, zone);
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(offset * 3.0, -offset, offset * 2.0),
                Quat::IDENTITY,
                Vec3::ONE,
            ),
        );
    }
    world
}

/// The same shape mix, priorities and fully overridden profiles in 2D.
pub fn crowded_world_2d() -> World {
    let mut world = install_basic_world();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape2D::Global,
            1 => ZoneShape2D::Rect {
                size: Vector2::splat(8.0),
            },
            _ => ZoneShape2D::Circle { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let zone = Zone2D::default()
            .with_shape(shape)
            .with_priority((index * 7 % 13) as i32 - 6)
            .with_blend_distance(4.0)
            .with_weight(0.5 + offset * 0.5)
            .with_profile_handle(loaded(fog_profile(&world, offset)));
        let entity = world.spawn();
        world.add_component(entity, zone);
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::new(offset * 3.0, -offset), 0.0, glam::Vec2::ONE),
        );
    }
    world
}

pub fn crowded_multi_type_world_3d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, i as f32 / 16.0, i)))
        .collect();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape3D::Global,
            1 => ZoneShape3D::Box {
                size: Vector3::splat(8.0),
            },
            _ => ZoneShape3D::Sphere { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let entity = world.spawn();
        world.add_component(
            entity,
            Zone3D::default()
                .with_shape(shape)
                .with_priority((index * 7 % 13) as i32 - 6)
                .with_blend_distance(4.0)
                .with_weight(0.5 + offset * 0.5)
                .with_profile_handle(handles[index % handles.len()].clone()),
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(offset * 3.0, -offset, offset * 2.0),
                Quat::IDENTITY,
                Vec3::ONE,
            ),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn crowded_multi_type_world_2d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, i as f32 / 16.0, i)))
        .collect();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape2D::Global,
            1 => ZoneShape2D::Rect {
                size: Vector2::splat(8.0),
            },
            _ => ZoneShape2D::Circle { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let entity = world.spawn();
        world.add_component(
            entity,
            Zone2D::default()
                .with_shape(shape)
                .with_priority((index * 7 % 13) as i32 - 6)
                .with_blend_distance(4.0)
                .with_weight(0.5 + offset * 0.5)
                .with_profile_handle(handles[index % handles.len()].clone()),
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::new(offset * 3.0, -offset), 0.0, glam::Vec2::ONE),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn sparse_world_3d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, (i + 1) as f32 / 16.0, i)))
        .collect();
    let hull_points = chamfered_prism_hull(0.5);

    // 1 global + 4 focal zones hitting varying subsets of POINTS_3D[0..8].
    let focal: [(ZoneShape3D, Vec3, f32, i32); 5] = [
        (ZoneShape3D::Global, Vec3::ZERO, 0.0, -10),
        (
            ZoneShape3D::Box {
                size: Vector3::new(1.1, 1.5, 1.5),
            },
            Vec3::new(0.15, 0.5, 0.0),
            0.35,
            1,
        ),
        (
            ZoneShape3D::Capsule {
                radius: 0.35,
                half_height: 0.35,
            },
            Vec3::new(0.75, 0.5, 0.0),
            0.25,
            2,
        ),
        (
            ZoneShape3D::Cylinder {
                radius: 0.4,
                half_height: 0.4,
            },
            Vec3::new(0.90, 0.5, 0.0),
            0.30,
            3,
        ),
        (
            ZoneShape3D::ConvexHull {
                points: hull_points.clone().to_script(),
            },
            Vec3::new(1.35, 0.5, 0.0),
            0.30,
            4,
        ),
    ];
    for (idx, (shape, position, blend_distance, priority)) in focal.into_iter().enumerate() {
        let e = world.spawn();
        world.add_component(
            e,
            Zone3D::default()
                .with_shape(shape)
                .with_priority(priority)
                .with_blend_distance(blend_distance)
                .with_weight(0.8)
                .with_layers(1)
                .with_profile_handle(handles[idx].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
        );
    }

    for i in 0..(SPARSE_ZONES - 5) {
        let shape = match i % 5 {
            0 => ZoneShape3D::Box {
                size: Vector3::splat(3.0),
            },
            1 => ZoneShape3D::Sphere { radius: 1.5 },
            2 => ZoneShape3D::Capsule {
                radius: 0.8,
                half_height: 1.0,
            },
            3 => ZoneShape3D::Cylinder {
                radius: 1.0,
                half_height: 1.2,
            },
            _ => ZoneShape3D::ConvexHull {
                points: hull_points.clone().to_script(),
            },
        };
        let gx = (i % 16) as f32;
        let gy = ((i / 16) % 16) as f32;
        let gz = (i / 256) as f32;
        let position = Vec3::new(100.0 + gx * 30.0, 100.0 + gy * 30.0, 100.0 + gz * 30.0);
        let layers = if i.is_multiple_of(16) {
            1
        } else {
            1_u32 << ((i % 15) + 1)
        };
        let e = world.spawn();
        world.add_component(
            e,
            Zone3D::default()
                .with_shape(shape)
                .with_priority((i % 11) as i32 - 5)
                .with_blend_distance(2.0)
                .with_weight(0.75)
                .with_layers(layers)
                .with_profile_handle(handles[i % handles.len()].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn sparse_world_2d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, (i + 1) as f32 / 16.0, i)))
        .collect();
    let poly_points = notched_comb_polygon(0.5);

    let focal: [(ZoneShape2D, Vec2, f32, i32); 5] = [
        (ZoneShape2D::Global, Vec2::ZERO, 0.0, -10),
        (
            ZoneShape2D::Rect {
                size: Vector2::new(1.1, 1.5),
            },
            Vec2::new(0.15, 0.5),
            0.35,
            1,
        ),
        (
            ZoneShape2D::Capsule {
                radius: 0.35,
                half_height: 0.35,
            },
            Vec2::new(0.75, 0.5),
            0.25,
            2,
        ),
        (
            ZoneShape2D::Polygon {
                points: poly_points.clone().to_script(),
            },
            Vec2::new(0.90, 0.5),
            0.30,
            3,
        ),
        (ZoneShape2D::Circle { radius: 0.55 }, Vec2::new(1.35, 0.5), 0.30, 4),
    ];
    for (idx, (shape, position, blend_distance, priority)) in focal.into_iter().enumerate() {
        let e = world.spawn();
        world.add_component(
            e,
            Zone2D::default()
                .with_shape(shape)
                .with_priority(priority)
                .with_blend_distance(blend_distance)
                .with_weight(0.8)
                .with_layers(1)
                .with_profile_handle(handles[idx].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE),
        );
    }

    for i in 0..(SPARSE_ZONES - 5) {
        let shape = match i % 4 {
            0 => ZoneShape2D::Rect {
                size: Vector2::splat(3.0),
            },
            1 => ZoneShape2D::Circle { radius: 1.5 },
            2 => ZoneShape2D::Capsule {
                radius: 0.8,
                half_height: 1.0,
            },
            _ => ZoneShape2D::Polygon {
                points: poly_points.clone().to_script(),
            },
        };
        let gx = (i % 64) as f32;
        let gy = (i / 64) as f32;
        let position = Vec2::new(100.0 + gx * 30.0, 100.0 + gy * 30.0);
        let layers = if i.is_multiple_of(16) {
            1
        } else {
            1_u32 << ((i % 15) + 1)
        };
        let e = world.spawn();
        world.add_component(
            e,
            Zone2D::default()
                .with_shape(shape)
                .with_priority((i % 11) as i32 - 5)
                .with_blend_distance(2.0)
                .with_weight(0.75)
                .with_layers(layers)
                .with_profile_handle(handles[i % handles.len()].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn complex_shapes_world_3d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, (i + 1) as f32 / 16.0, i)))
        .collect();
    let hull_points = chamfered_prism_hull(1.0);
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape3D::Capsule {
                radius: 0.75,
                half_height: 0.8,
            },
            1 => ZoneShape3D::Cylinder {
                radius: 0.8,
                half_height: 0.8,
            },
            _ => ZoneShape3D::ConvexHull {
                points: hull_points.clone().to_script(),
            },
        };
        let offset = index as f32 / ZONES as f32;
        let e = world.spawn();
        world.add_component(
            e,
            Zone3D::default()
                .with_shape(shape)
                .with_priority((index * 7 % 13) as i32 - 6)
                .with_blend_distance(4.0)
                .with_weight(0.5 + offset * 0.5)
                .with_layers(1)
                .with_profile_handle(handles[index % handles.len()].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_3d(
                Vec3::new(0.875 + (offset - 0.5) * 3.0, 0.5 + (offset - 0.5) * 1.5, 0.0),
                Quat::from_rotation_y(offset * 0.5),
                Vec3::ONE,
            ),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn complex_shapes_world_2d() -> (World, BenchBindings) {
    let (mut world, b) = install_full_world();
    let handles: Vec<_> = (0..16)
        .map(|i| loaded(full_profile(&world, &b, (i + 1) as f32 / 16.0, i)))
        .collect();
    let poly_points = notched_comb_polygon(1.0);
    for index in 0..ZONES {
        let shape = match index % 2 {
            0 => ZoneShape2D::Capsule {
                radius: 0.75,
                half_height: 0.8,
            },
            _ => ZoneShape2D::Polygon {
                points: poly_points.clone().to_script(),
            },
        };
        let offset = index as f32 / ZONES as f32;
        let e = world.spawn();
        world.add_component(
            e,
            Zone2D::default()
                .with_shape(shape)
                .with_priority((index * 7 % 13) as i32 - 6)
                .with_blend_distance(4.0)
                .with_weight(0.5 + offset * 0.5)
                .with_layers(1)
                .with_profile_handle(handles[index % handles.len()].clone()),
        );
        world.add_component(
            e,
            acacia_ecs::engine::world_transform_2d(
                Vec2::new(0.875 + (offset - 0.5) * 3.0, 0.5 + (offset - 0.5) * 1.5),
                offset * 0.25,
                Vec2::ONE,
            ),
        );
    }
    prepare_zones(&mut world);
    (world, b)
}

pub fn resolve_all_render_3d(q: &ZoneQuery3D<'_>, b: &BenchBindings) {
    black_box(q.resolve(&b.bloom, RenderBloom::default(), None).unwrap());
    black_box(
        q.resolve(&b.color_grading, RenderColorGrading::default(), None)
            .unwrap(),
    );
    black_box(q.resolve(&b.tonemap, RenderTonemap::default(), None).unwrap());
    black_box(q.resolve(&b.dof, RenderDepthOfField::default(), None).unwrap());
    black_box(q.resolve(&b.motion_blur, RenderMotionBlur::default(), None).unwrap());
    black_box(
        q.resolve(&b.contact_shadow, RenderContactShadow::default(), None)
            .unwrap(),
    );
    black_box(q.resolve(&b.exposure, RenderExposure::default(), None).unwrap());
    black_box(q.resolve(&b.atmosphere, RenderAtmosphere::default(), None).unwrap());
    black_box(q.resolve(&b.clouds, RenderCloudCoverage::default(), None).unwrap());
}

pub fn resolve_all_render_2d(q: &ZoneQuery2D<'_>, b: &BenchBindings) {
    black_box(q.resolve(&b.bloom, RenderBloom::default(), None).unwrap());
    black_box(
        q.resolve(&b.color_grading, RenderColorGrading::default(), None)
            .unwrap(),
    );
    black_box(q.resolve(&b.tonemap, RenderTonemap::default(), None).unwrap());
    black_box(q.resolve(&b.dof, RenderDepthOfField::default(), None).unwrap());
    black_box(q.resolve(&b.motion_blur, RenderMotionBlur::default(), None).unwrap());
    black_box(
        q.resolve(&b.contact_shadow, RenderContactShadow::default(), None)
            .unwrap(),
    );
    black_box(q.resolve(&b.exposure, RenderExposure::default(), None).unwrap());
    black_box(q.resolve(&b.atmosphere, RenderAtmosphere::default(), None).unwrap());
    black_box(q.resolve(&b.clouds, RenderCloudCoverage::default(), None).unwrap());
}

pub fn eval_multi_output_3d(snap: &ZoneSnapshot3D, b: &BenchBindings, buf: &mut ZoneQueryBuffer) {
    for point in [POINTS_3D[0], POINTS_3D[7]] {
        let q = snap.query_into(black_box(point), ZoneLayerMask::ALL, buf).unwrap();
        resolve_all_render_3d(&q, b);
    }
}

pub fn eval_multi_output_2d(snap: &ZoneSnapshot2D, b: &BenchBindings, buf: &mut ZoneQueryBuffer) {
    for point in [POINTS_2D[0], POINTS_2D[7]] {
        let q = snap.query_into(black_box(point), ZoneLayerMask::ALL, buf).unwrap();
        resolve_all_render_2d(&q, b);
    }
}

pub fn eval_audio_listener_block_3d(snap: &ZoneSnapshot3D, b: &BenchBindings, buf: &mut ZoneQueryBuffer) {
    for (slot, point) in POINTS_3D[..4].iter().enumerate() {
        let listener_bit = 1_u32 << slot;
        let q = snap.query_into(black_box(*point), ZoneLayerMask::ALL, buf).unwrap();
        let pred = |send: &AudioSend| (send.listener_mask.value & listener_bit) != 0;
        black_box(q.contributions(&b.audio, Some(&pred)).unwrap());
    }
}

pub fn eval_audio_listener_block_2d(snap: &ZoneSnapshot2D, b: &BenchBindings, buf: &mut ZoneQueryBuffer) {
    for (slot, point) in POINTS_2D[..4].iter().enumerate() {
        let listener_bit = 1_u32 << slot;
        let q = snap.query_into(black_box(*point), ZoneLayerMask::ALL, buf).unwrap();
        let pred = |send: &AudioSend| (send.listener_mask.value & listener_bit) != 0;
        black_box(q.contributions(&b.audio, Some(&pred)).unwrap());
    }
}

pub struct DirtyZoneRig3D {
    pub world: World,
    entities: Vec<Entity>,
    cursor: usize,
    sign: f32,
}

impl DirtyZoneRig3D {
    pub fn new(sparse: bool) -> Self {
        let mut world = if sparse { sparse_world_3d().0 } else { crowded_world() };
        prepare_zones(&mut world);
        let mut entities = Vec::new();
        world.query_each::<(Entity, &Zone3D), acacia_ecs::Active, ()>(|(e, zone)| {
            if !matches!(zone.shape(), ZoneShape3D::Global) {
                entities.push(e);
            }
        });
        Self {
            world,
            entities,
            cursor: 0,
            sign: 1.0,
        }
    }

    pub fn dirty_next(&mut self) {
        let e = self.entities[self.cursor];
        self.cursor = (self.cursor + 1) % self.entities.len();
        self.sign = -self.sign;
        let mut global = self.world.get_component_mut::<WorldTransform3D>(e).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            global.position().to_glam() + Vec3::X * (0.05 * self.sign),
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
    }
}

pub struct DirtyZoneRig2D {
    pub world: World,
    entities: Vec<Entity>,
    cursor: usize,
    sign: f32,
}

impl DirtyZoneRig2D {
    pub fn new(sparse: bool) -> Self {
        let mut world = if sparse {
            sparse_world_2d().0
        } else {
            crowded_world_2d()
        };
        prepare_zones(&mut world);
        let mut entities = Vec::new();
        world.query_each::<(Entity, &Zone2D), acacia_ecs::Active, ()>(|(e, zone)| {
            if !matches!(zone.shape(), ZoneShape2D::Global) {
                entities.push(e);
            }
        });
        Self {
            world,
            entities,
            cursor: 0,
            sign: 1.0,
        }
    }

    pub fn dirty_next(&mut self) {
        let e = self.entities[self.cursor];
        self.cursor = (self.cursor + 1) % self.entities.len();
        self.sign = -self.sign;
        let mut global = self.world.get_component_mut::<WorldTransform2D>(e).unwrap();
        *global = acacia_ecs::engine::world_transform_2d(
            global.position().to_glam() + Vec2::X * (0.05 * self.sign),
            global.rotation(),
            global.scale().to_glam(),
        );
    }
}

pub struct DirtyProfileRig {
    pub world: World,
    handle: Handle<ZoneProfile>,
    variants: [ZoneProfile; 2],
    toggle: usize,
}

impl DirtyProfileRig {
    pub fn new_3d() -> Self {
        let (world, b) = crowded_multi_type_world_3d();
        let mut handle = None;
        world.query_each::<&Zone3D, acacia_ecs::Active, ()>(|zone| {
            if handle.is_none() {
                handle = Some(zone.profile_handle().clone());
            }
        });
        let variants = [full_profile(&world, &b, 0.25, 0), full_profile(&world, &b, 0.75, 1)];
        Self {
            world,
            handle: handle.unwrap(),
            variants,
            toggle: 0,
        }
    }

    pub fn new_2d() -> Self {
        let (world, b) = crowded_multi_type_world_2d();
        let mut handle = None;
        world.query_each::<&Zone2D, acacia_ecs::Active, ()>(|zone| {
            if handle.is_none() {
                handle = Some(zone.profile_handle().clone());
            }
        });
        let variants = [full_profile(&world, &b, 0.25, 0), full_profile(&world, &b, 0.75, 1)];
        Self {
            world,
            handle: handle.unwrap(),
            variants,
            toggle: 0,
        }
    }

    pub fn dirty_next(&mut self) {
        self.toggle ^= 1;
        assert!(acacia_loader::engine::handle_reload_with(
            &self.handle,
            self.variants[self.toggle].clone()
        ));
    }
}
