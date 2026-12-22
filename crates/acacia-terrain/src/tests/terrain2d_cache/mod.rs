use super::*;
use acacia_app::App;
use acacia_core::{Asset, Rect};
use acacia_loader::Handle;
use acacia_render2d::Sprite;
use glam::Vec2;

use crate::terrain2d::{ShapeAngleRange, ShapeFill, ShapePoint, ShapeTangentMode, TerrainPlugin2D};

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn terrain() -> Terrain2D {
    let mut terrain = Terrain2D::default();
    terrain.profile = ready(ShapeProfile {
        fill: ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        ..ShapeProfile::default()
    });
    terrain
        .set_points(&[
            ShapePoint::linear(Vec2::ZERO),
            ShapePoint::linear(Vec2::new(4.0, 0.0)),
            ShapePoint::linear(Vec2::splat(4.0)),
            ShapePoint::linear(Vec2::new(0.0, 4.0)),
        ])
        .unwrap();
    terrain
}

fn setup(terrain: Terrain2D) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);
    (app, entity)
}

#[test]
fn editing_a_point_rebuilds_the_mesh_once() {
    let (mut app, entity) = setup(terrain());
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let revision = app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision;
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision,
        revision
    );

    {
        let terrain = app.world.get_component_mut::<Terrain2D>(entity).unwrap();
        terrain.set_point(2, ShapePoint::linear(Vec2::splat(6.0))).unwrap();
    }
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
    assert_eq!(cache.revision, revision + 1);
    assert_eq!(cache.mesh.bounds.max(), Vec2::splat(6.0));
    drop(cache);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision,
        revision + 1
    );
}

#[test]
fn mesh_waits_for_the_profile_sprites() {
    let sprite = Handle::new(AssetId::new());
    let mut terrain = terrain();
    terrain.profile = ready(ShapeProfile {
        angle_ranges: vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 0,
            sprites: vec![sprite.clone()],
        }],
        ..ShapeProfile::default()
    });
    let (mut app, entity) = setup(terrain);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert!(app.world.get_component::<ShapeMeshCache>(entity).is_none());

    assert!(acacia_loader::engine::handle_set_loading(&sprite));
    assert!(acacia_loader::engine::handle_set_loaded(
        &sprite,
        Sprite::from_atlas(
            Handle::new(AssetId::new()),
            Rect::from_min_max(Vec2::ZERO, Vec2::splat(100.0)),
            Vec2::splat(0.5),
            100.0,
        )
    ));
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
    assert_eq!(cache.revision, 1);
    assert!(!cache.mesh.edge_batches.is_empty());
}

#[test]
fn replacing_the_component_rebuilds_changed_points() {
    let original = terrain();
    let (mut app, entity) = setup(original.clone());
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let mut replacement = original;
    replacement.set_point(2, ShapePoint::linear(Vec2::splat(8.0))).unwrap();
    let points = replacement.get_points().to_vec();
    let profile = replacement.profile;
    let mut replacement = Terrain2D::default();
    replacement.profile = profile;
    replacement.set_points(&points).unwrap();
    assert_eq!(replacement.revision(), 1);
    app.world.add_component(entity, replacement);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
    assert_eq!(cache.revision, 2);
    assert_eq!(cache.mesh.bounds.max(), Vec2::splat(8.0));
}

#[test]
fn reloading_a_profile_rebuilds_the_mesh_once() {
    let terrain = terrain();
    let profile = terrain.profile.clone();
    let (mut app, entity) = setup(terrain);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let mut reloaded = profile.get().unwrap().as_ref().clone();
    reloaded.fill.offset = 0.5;
    assert!(acacia_loader::engine::handle_reload_with(&profile, reloaded));
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
    assert_eq!(cache.revision, 2);
    assert_eq!(cache.mesh.bounds.min(), Vec2::splat(0.5));
    drop(cache);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert_eq!(app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision, 2);
}

#[test]
fn replacing_equivalent_component_restores_cached_local_bounds() {
    let original = terrain();
    let (mut app, entity) = setup(original.clone());
    rebuild_terrain_2d_mesh_system(&mut app.world);
    let bounds = app.world.get_component::<Terrain2D>(entity).unwrap().local_bounds();
    assert_eq!(bounds.max(), Vec2::splat(4.0));
    app.world.add_component(entity, original);
    rebuild_terrain_2d_mesh_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<Terrain2D>(entity).unwrap().local_bounds(),
        bounds
    );
    assert_eq!(app.world.get_component::<ShapeMeshCache>(entity).unwrap().revision, 1);
}

#[test]
fn continuous_point_edits_preserve_the_other_tangents_length() {
    let mut terrain = terrain();
    let point = ShapePoint::curved(
        Vec2::ZERO,
        Vec2::new(-3.0, 0.0),
        Vec2::new(5.0, 0.0),
        ShapeTangentMode::Continuous,
    );
    terrain.set_point(0, point).unwrap();

    let mut point = terrain.point(0).unwrap();
    point.right_tangent = Vec2::new(0.0, 10.0);
    terrain.set_point(0, point).unwrap();
    let point = terrain.point(0).unwrap();
    assert_eq!(point.left_tangent, Vec2::new(0.0, -3.0));
    assert_eq!(point.right_tangent, Vec2::new(0.0, 10.0));

    let mut point = point;
    point.left_tangent = Vec2::new(4.0, 0.0);
    terrain.set_point(0, point).unwrap();
    let point = terrain.point(0).unwrap();
    assert_eq!(point.left_tangent, Vec2::new(4.0, 0.0));
    assert_eq!(point.right_tangent, Vec2::new(-10.0, 0.0));
    assert_eq!(point.mode, ShapeTangentMode::Continuous);

    let revision = terrain.revision();
    terrain.set_point(0, point).unwrap();
    assert_eq!(terrain.revision(), revision);
}

#[test]
fn invalid_point_replacements_leave_points_and_revision_unchanged() {
    let mut terrain = terrain();
    let points = terrain.get_points().to_vec();
    let revision = terrain.revision();
    for invalid in [
        ShapePoint {
            position: Vec2::new(f32::NAN, 0.0),
            ..ShapePoint::default()
        },
        ShapePoint {
            left_tangent: Vec2::new(f32::INFINITY, 0.0),
            ..ShapePoint::default()
        },
        ShapePoint {
            right_tangent: Vec2::new(0.0, f32::NEG_INFINITY),
            ..ShapePoint::default()
        },
        ShapePoint {
            height: f32::NAN,
            ..ShapePoint::default()
        },
        ShapePoint {
            height: -1.0,
            ..ShapePoint::default()
        },
    ] {
        let mut replacement = points.clone();
        replacement[0].position = Vec2::splat(20.0);
        *replacement.last_mut().unwrap() = invalid;
        assert!(terrain.set_points(&replacement).is_err());
        assert_eq!(terrain.get_points(), points);
        assert_eq!(terrain.revision(), revision);

        assert!(terrain.set_point(0, invalid).is_err());
        assert_eq!(terrain.get_points(), points);
        assert_eq!(terrain.revision(), revision);
    }
    assert!(terrain.validate_fields().is_ok());
}

#[test]
fn invalid_settings_are_rejected_without_changing_points() {
    let original = terrain();
    let rejected = |terrain: Terrain2D| {
        assert!(terrain.validate_fields().is_err(), "settings must be rejected");
        assert_eq!(terrain.get_points(), original.get_points());
        assert_eq!(terrain.revision(), original.revision());
    };
    for detail in [0, 65] {
        let mut terrain = original.clone();
        terrain.spline_detail = detail;
        rejected(terrain);
        let mut terrain = original.clone();
        terrain.collider_detail = detail;
        rejected(terrain);
    }
    for angle in [-1.0, 181.0, f32::NAN, f32::INFINITY] {
        let mut terrain = original.clone();
        terrain.corner_angle_threshold = angle;
        rejected(terrain);
    }
    for pixels_per_unit in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut terrain = original.clone();
        terrain.fill_pixels_per_unit = pixels_per_unit;
        rejected(terrain);
    }
    for value in [f32::NAN, f32::NEG_INFINITY] {
        let mut terrain = original.clone();
        terrain.collider_offset = value;
        rejected(terrain);
        for channel in 0..4 {
            let mut terrain = original.clone();
            match channel {
                0 => terrain.color.r = value,
                1 => terrain.color.g = value,
                2 => terrain.color.b = value,
                _ => terrain.color.a = value,
            }
            rejected(terrain);
        }
    }

    let mut boundary = original;
    boundary.spline_detail = 1;
    boundary.collider_detail = 64;
    boundary.corner_angle_threshold = 0.0;
    boundary.fill_pixels_per_unit = 0.5;
    boundary.collider_offset = -1.0;
    boundary.color.r = 2.0;
    assert!(boundary.validate_fields().is_ok());
    boundary.corner_angle_threshold = 180.0;
    assert!(boundary.validate_fields().is_ok());
}

#[cfg(feature = "authoring")]
#[test]
fn point_descriptor_defaults_match_a_new_shape_point() {
    use acacia_api_desc::{DescriptorValue, FieldType};
    use acacia_node::NodeComponent as _;

    let descriptor = Terrain2D::component_descriptor();
    assert_eq!(descriptor.icon.as_deref(), Some(acacia_api_desc::EditorIcons::MAP));
    let points = descriptor.fields.iter().find(|field| field.name == "Points").unwrap();
    let FieldType::Array { element } = &points.ty else {
        panic!("Points must describe an array");
    };
    let FieldType::Table { fields } = element.as_ref() else {
        panic!("Points elements must describe tables");
    };
    let height = fields.iter().find(|field| field.name == "Height").unwrap();
    let corner = fields.iter().find(|field| field.name == "Corner").unwrap();
    assert_eq!(height.default_value, Some(DescriptorValue::new(1.0)));
    assert_eq!(corner.default_value, Some(DescriptorValue::new(true)));
}
