use super::*;
use acacia_app::App;
use acacia_core::{Asset, Rect};
use acacia_loader::Handle;
use acacia_render2d::Sprite;
use acacia_spline::{Spline2D, SplineData, SplineError, SplinePoint2D, SplineTangentMode};
use glam::Vec2;

use crate::terrain2d::{ShapeAngleRange, ShapeFill, ShapePointStyle, TerrainError, TerrainPlugin2D};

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
    let square = [Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)];
    let points = square.into_iter().map(linear).collect();
    terrain
        .set_spline(
            Spline2D::default().with_points(points).unwrap().with_closed(true),
            SplineData::new(vec![ShapePointStyle::default(); 4]),
        )
        .unwrap();
    terrain
}

fn linear(position: Vec2) -> SplinePoint2D {
    SplinePoint2D {
        position,
        ..SplinePoint2D::default()
    }
}

fn style() -> ShapePointStyle {
    ShapePointStyle::default()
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
        let mut terrain = app.world.get_component_mut::<Terrain2D>(entity).unwrap();
        terrain.set_point(2, linear(Vec2::splat(6.0)), style()).unwrap();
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
    replacement.set_point(2, linear(Vec2::splat(8.0)), style()).unwrap();
    let spline = replacement.spline().clone();
    let styles = replacement.point_styles().clone();
    let profile = replacement.profile;
    let mut replacement = Terrain2D::default();
    replacement.profile = profile;
    replacement.set_spline(spline, styles).unwrap();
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
    let point = SplinePoint2D {
        position: Vec2::ZERO,
        in_tangent: Vec2::new(-3.0, 0.0),
        out_tangent: Vec2::new(5.0, 0.0),
        mode: SplineTangentMode::Continuous,
    };
    terrain.set_point(0, point, style()).unwrap();

    let mut point = terrain.point(0).unwrap();
    point.out_tangent = Vec2::new(0.0, 10.0);
    terrain.set_point(0, point, style()).unwrap();
    let point = terrain.point(0).unwrap();
    assert_eq!(point.in_tangent, Vec2::new(0.0, -3.0));
    assert_eq!(point.out_tangent, Vec2::new(0.0, 10.0));

    let mut point = point;
    point.in_tangent = Vec2::new(4.0, 0.0);
    terrain.set_point(0, point, style()).unwrap();
    let point = terrain.point(0).unwrap();
    assert_eq!(point.in_tangent, Vec2::new(4.0, 0.0));
    assert_eq!(point.out_tangent, Vec2::new(-10.0, 0.0));
    assert_eq!(point.mode, SplineTangentMode::Continuous);

    let revision = terrain.revision();
    terrain.set_point(0, point, style()).unwrap();
    assert_eq!(terrain.revision(), revision);

    // A broken point keeps each tangent as given.
    let broken = SplinePoint2D {
        out_tangent: Vec2::new(0.0, 2.0),
        mode: SplineTangentMode::Broken,
        ..point
    };
    terrain.set_point(0, broken, style()).unwrap();
    assert_eq!(terrain.point(0), Some(broken));
}

#[test]
fn points_and_styles_edit_together() {
    let original = terrain();
    let mut terrain = original.clone();
    let raised = ShapePointStyle {
        height: 2.0,
        sprite_variant: 3,
        corner: false,
    };
    terrain.insert_point(1, linear(Vec2::new(2.0, -1.0)), raised).unwrap();
    assert_eq!(terrain.spline().points().len(), 5);
    assert_eq!(terrain.point_styles().len(), 5);
    assert_eq!(terrain.point(1).unwrap().position, Vec2::new(2.0, -1.0));
    assert_eq!(terrain.point_styles().get(1), Some(&raised));
    assert_eq!(terrain.point_styles().get(2), Some(&style()));
    assert!(terrain.spline().closed());

    terrain.insert_point(5, linear(Vec2::new(-1.0, 2.0)), style()).unwrap();
    assert_eq!(terrain.point(5).unwrap().position, Vec2::new(-1.0, 2.0));
    terrain.remove_point(1).unwrap();
    terrain.remove_point(4).unwrap();
    assert_eq!(terrain.spline(), original.spline());
    assert_eq!(terrain.point_styles(), original.point_styles());
    assert_eq!(terrain.revision(), 5);

    assert_eq!(terrain.point(4), None);
    assert_eq!(terrain.point_styles().get(4), None);
    assert_eq!(
        terrain.insert_point(5, linear(Vec2::ZERO), style()),
        Err(TerrainError::PointIndex)
    );
    assert_eq!(terrain.remove_point(4), Err(TerrainError::PointIndex));
    assert_eq!(
        terrain.set_point(4, linear(Vec2::ZERO), style()),
        Err(TerrainError::PointIndex)
    );
    assert_eq!(terrain.revision(), 5);

    // Opening the shape is a change of spline.
    let open = terrain.spline().clone().with_closed(false);
    terrain.set_spline(open, terrain.point_styles().clone()).unwrap();
    assert!(!terrain.spline().closed());
    assert_eq!(terrain.revision(), 6);
    let same = terrain.spline().clone();
    terrain.set_spline(same, terrain.point_styles().clone()).unwrap();
    assert_eq!(terrain.revision(), 6);
}

#[test]
fn invalid_point_replacements_leave_points_and_revision_unchanged() {
    let mut terrain = terrain();
    let spline = terrain.spline().clone();
    let styles = terrain.point_styles().clone();
    let revision = terrain.revision();
    let unchanged = |terrain: &Terrain2D| {
        assert_eq!(terrain.spline(), &spline);
        assert_eq!(terrain.point_styles(), &styles);
        assert_eq!(terrain.revision(), revision);
    };
    let non_finite = Err(TerrainError::Spline(SplineError::NonFinitePoint));
    for invalid in [
        linear(Vec2::new(f32::NAN, 0.0)),
        SplinePoint2D {
            in_tangent: Vec2::new(f32::INFINITY, 0.0),
            ..SplinePoint2D::default()
        },
        SplinePoint2D {
            out_tangent: Vec2::new(0.0, f32::NEG_INFINITY),
            ..SplinePoint2D::default()
        },
    ] {
        assert_eq!(terrain.set_point(0, invalid, style()), non_finite);
        unchanged(&terrain);
        assert_eq!(terrain.insert_point(0, invalid, style()), non_finite);
        unchanged(&terrain);
    }
    for height in [f32::NAN, f32::INFINITY, -1.0] {
        let invalid = ShapePointStyle { height, ..style() };
        assert_eq!(
            terrain.set_point(0, linear(Vec2::ZERO), invalid),
            Err(TerrainError::PointHeight)
        );
        unchanged(&terrain);
        assert_eq!(
            terrain.insert_point(0, linear(Vec2::ZERO), invalid),
            Err(TerrainError::PointHeight)
        );
        unchanged(&terrain);
        let mut replacement = styles.values().to_vec();
        replacement[3] = invalid;
        assert_eq!(
            terrain.set_spline(spline.clone(), SplineData::new(replacement)),
            Err(TerrainError::PointHeight)
        );
        unchanged(&terrain);
    }
    assert_eq!(
        terrain.set_spline(spline.clone(), SplineData::new(vec![style(); 3])),
        Err(TerrainError::PointStyleCount)
    );
    unchanged(&terrain);
    let flat = ShapePointStyle { height: 0.0, ..style() };
    assert_eq!(terrain.set_point(0, linear(Vec2::ZERO), flat), Ok(()));
    assert!(terrain.validate_fields().is_ok());
}

#[test]
fn invalid_settings_are_rejected_without_changing_points() {
    let original = terrain();
    let rejected = |terrain: Terrain2D| {
        assert!(terrain.validate_fields().is_err(), "settings must be rejected");
        assert_eq!(terrain.spline(), original.spline());
        assert_eq!(terrain.point_styles(), original.point_styles());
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

    let mut short = original.clone();
    short.shape.styles = SplineData::new(vec![style(); 3]);
    assert_eq!(short.validate_fields(), Err(TerrainError::PointStyleCount));
    let mut negative = original.clone();
    negative.shape.styles = SplineData::new(vec![
        ShapePointStyle {
            height: -0.5,
            ..style()
        };
        4
    ]);
    assert_eq!(negative.validate_fields(), Err(TerrainError::PointHeight));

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
fn point_descriptor_defaults_match_a_new_point_style() {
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
    let names: Vec<_> = fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Position",
            "InTangent",
            "OutTangent",
            "Mode",
            "Height",
            "SpriteVariant",
            "Corner"
        ]
    );
    let height = fields.iter().find(|field| field.name == "Height").unwrap();
    let corner = fields.iter().find(|field| field.name == "Corner").unwrap();
    assert_eq!(height.default_value, Some(DescriptorValue::new(1.0)));
    assert_eq!(corner.default_value, Some(DescriptorValue::new(true)));
    let closed = descriptor.fields.iter().find(|field| field.name == "Closed").unwrap();
    assert_eq!(closed.ty, FieldType::Bool);
    assert_eq!(closed.default_value, Some(DescriptorValue::new(true)));
}
