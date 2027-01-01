use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use std::collections::HashMap;

use acacia_spline::SplinePoint2D;

use super::*;
use crate::{ShapeAngleRange, ShapeCornerKind, ShapeCornerSprite, ShapeFill};

const EPSILON: f32 = 1e-4;

/// Sprites by asset id, each in an atlas of its own.
#[derive(Default)]
struct Sprites(HashMap<AssetId, Sprite>);

impl Sprites {
    /// Adds a sprite of `width` x `height` texels at `(x, y)` in its atlas,
    /// centred pivot, and returns its id.
    fn add(&mut self, x: f32, y: f32, width: f32, height: f32, pixels_per_unit: f32) -> AssetId {
        let id = AssetId::new();
        let rect = Rect::from_min_max(Vector2::new(x, y), Vector2::new(x + width, y + height));
        let sprite = acacia_render2d::engine::sprite_from_atlas(
            Handle::new(AssetId::new()),
            rect,
            Vec2::splat(0.5),
            pixels_per_unit,
        );
        self.0.insert(id, sprite);
        id
    }

    fn atlas(&self, sprite: AssetId) -> AssetId {
        self.0[&sprite].atlas().id()
    }

    fn rect(&self, sprite: AssetId) -> Rect {
        self.0[&sprite].rect()
    }

    fn build(&self, shape: &Shape, settings: &ShapeMeshSettings, profile: &ShapeProfile) -> ShapeMesh {
        let spline = Spline2D::default()
            .with_points(shape.points.clone())
            .unwrap()
            .with_closed(shape.closed);
        let styles = SplineData::new(shape.styles.clone());
        ShapeMesh::build(&spline, &styles, settings, profile, |id| self.0.get(&id))
    }
}

/// The spline points of a shape, a style per point and whether it closes.
#[derive(Debug, Clone)]
struct Shape {
    points: Vec<SplinePoint2D>,
    styles: Vec<ShapePointStyle>,
    closed: bool,
}

impl Shape {
    fn open(self) -> Self {
        Self { closed: false, ..self }
    }
}

/// A closed shape of linear points with the default style.
fn linear(points: &[[f32; 2]]) -> Shape {
    Shape {
        points: points
            .iter()
            .map(|&position| SplinePoint2D {
                position: Vec2::from(position).to_script(),
                ..SplinePoint2D::default()
            })
            .collect(),
        styles: vec![ShapePointStyle::default(); points.len()],
        closed: true,
    }
}

fn range(start: f32, end: f32, order: i32, sprites: &[AssetId]) -> ShapeAngleRange {
    ShapeAngleRange {
        start,
        end,
        order,
        sprites: sprites.iter().copied().map(Handle::new).collect(),
    }
}

fn batch(mesh: &ShapeMesh, atlas: AssetId) -> &ShapeEdgeBatch {
    mesh.edge_batches
        .iter()
        .find(|batch| batch.atlas == atlas)
        .unwrap_or_else(|| panic!("no batch for atlas {atlas:?} in {:?}", mesh.edge_batches))
}

fn span(vertices: &[ShapeVertex]) -> Rect {
    let first = vertices[0].position;
    vertices
        .iter()
        .fold(Rect::from_min_max(first.to_script(), first.to_script()), |b, v| {
            Rect::from_min_max(b.min().min(v.position.to_script()), b.max().max(v.position.to_script()))
        })
}

fn assert_close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < EPSILON, "expected {expected}, got {actual}");
}

fn assert_rect(actual: Rect, expected: Rect) {
    let near = actual.min().distance(expected.min()) < EPSILON && actual.max().distance(expected.max()) < EPSILON;
    assert!(near, "expected {expected:?}, got {actual:?}");
}

fn triangle_area(vertices: &[ShapeVertex], indices: &[u32]) -> f32 {
    indices
        .chunks(3)
        .map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| vertices[i as usize].position);
            (b - a).perp_dot(c - a).abs() * 0.5
        })
        .sum()
}

fn fill_only() -> ShapeProfile {
    ShapeProfile {
        fill: ShapeFill {
            texture: Some(AssetId::new()),
            normal_map: None,
            offset: 0.0,
        },
        ..ShapeProfile::default()
    }
}

/// The square `0..4` with a top range in one atlas, a left range in
/// another and, optionally, an outer top-left corner sprite.
struct SquareScene {
    sprites: Sprites,
    profile: ShapeProfile,
    top: AssetId,
    wall: AssetId,
    corner: AssetId,
}

fn square_scene() -> SquareScene {
    let mut sprites = Sprites::default();
    // 1 x 0.5 world units at 100 texels per unit.
    let top = sprites.add(0.0, 10.0, 100.0, 50.0, 100.0);
    let wall = sprites.add(0.0, 0.0, 100.0, 50.0, 100.0);
    // 1 x 1 world unit.
    let corner = sprites.add(0.0, 0.0, 64.0, 64.0, 64.0);
    let profile = ShapeProfile {
        angle_ranges: vec![range(-45.0, 45.0, 0, &[top]), range(45.0, 135.0, 1, &[wall])],
        corners: vec![ShapeCornerSprite {
            kind: ShapeCornerKind::OuterTopLeft,
            sprite: Handle::new(corner),
        }],
        ..ShapeProfile::default()
    };
    SquareScene {
        sprites,
        profile,
        top,
        wall,
        corner,
    }
}

fn square() -> Shape {
    linear(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]])
}

#[test]
fn square_fill_has_two_triangles_with_tiled_uvs() {
    let sprites = Sprites::default();
    let points = linear(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]);
    let mut profile = fill_only();
    let mesh = sprites.build(&points, &ShapeMeshSettings::default(), &profile);

    assert_eq!(mesh.fill_vertices.len(), 4);
    assert_eq!(mesh.fill_indices.len(), 6);
    assert_close(triangle_area(&mesh.fill_vertices, &mesh.fill_indices), 4.0);
    for vertex in &mesh.fill_vertices {
        // 100 texels per unit by default: the texture repeats every unit.
        assert!(vertex.uv.distance(vertex.position * 100.0) < EPSILON, "{vertex:?}");
    }
    assert!(mesh.edge_batches.is_empty());
    assert_eq!(mesh.bounds, Rect::from_min_max(Vector2::ZERO, Vector2::splat(2.0)));

    // The offset insets the fill along the joint normals.
    profile.fill.offset = 0.5;
    let settings = ShapeMeshSettings {
        fill_pixels_per_unit: 32.0,
        ..ShapeMeshSettings::default()
    };
    let inset = sprites.build(&points, &settings, &profile);
    assert_close(triangle_area(&inset.fill_vertices, &inset.fill_indices), 1.0);
    assert_rect(
        span(&inset.fill_vertices),
        Rect::from_min_max(Vector2::splat(0.5), Vector2::splat(1.5)),
    );
    let corner = inset
        .fill_vertices
        .iter()
        .find(|v| v.position.distance(Vec2::splat(1.5)) < EPSILON)
        .expect("inset corner");
    assert!(corner.uv.distance(Vec2::splat(48.0)) < EPSILON, "{corner:?}");

    // A profile without a fill texture has no fill.
    let bare = sprites.build(&points, &ShapeMeshSettings::default(), &ShapeProfile::default());
    assert!(bare.is_empty());
}

#[test]
fn top_side_uses_the_top_range_sprite() {
    let SquareScene {
        sprites,
        mut profile,
        top,
        wall,
        ..
    } = square_scene();
    profile.corners.clear();
    let mesh = sprites.build(&square(), &ShapeMeshSettings::default(), &profile);

    // The right and bottom sides face no range; top and left draw in
    // their range's order.
    assert_eq!(mesh.edge_batches.len(), 2);
    assert_eq!(mesh.edge_batches[0].atlas, sprites.atlas(top));
    assert_eq!(mesh.edge_batches[1].atlas, sprites.atlas(wall));

    // The top strip straddles y = 4 with its pivot row on the outline: a
    // quarter unit out and a quarter unit in. The end beside the left side
    // is mitred into it; the end beside the bare right side is square.
    let top_batch = batch(&mesh, sprites.atlas(top));
    assert_rect(
        span(&top_batch.vertices),
        Rect::from_min_max(Vector2::new(-0.25, 3.75), Vector2::new(4.0, 4.25)),
    );
    // The sprite's top texel row faces out.
    let top_rect = sprites.rect(top);
    for vertex in &top_batch.vertices {
        let expected = if vertex.position.y > 4.0 {
            top_rect.min().y
        } else {
            top_rect.max().y
        };
        assert_close(vertex.uv.y, expected);
    }

    let wall_batch = batch(&mesh, sprites.atlas(wall));
    assert_rect(
        span(&wall_batch.vertices),
        Rect::from_min_max(Vector2::new(-0.25, 0.0), Vector2::new(0.25, 4.25)),
    );
}

#[test]
fn run_fits_an_integer_number_of_copies() {
    let mut sprites = Sprites::default();
    let ground = sprites.add(10.0, 0.0, 100.0, 50.0, 100.0);
    let profile = ShapeProfile {
        angle_ranges: vec![range(-45.0, 45.0, 0, &[ground])],
        ..ShapeProfile::default()
    };
    let settings = ShapeMeshSettings::default();
    // 10.3 units of one-unit sprites: ten copies, each stretched to 1.03.
    let mesh = sprites.build(&linear(&[[0.0, 0.0], [10.3, 0.0]]).open(), &settings, &profile);

    let copies = batch(&mesh, sprites.atlas(ground));
    assert_eq!(copies.vertices.len(), 40);
    assert_eq!(copies.indices.len(), 60);
    let rect = sprites.rect(ground);
    for (copy, quad) in copies.vertices.chunks(4).enumerate() {
        let start = copy as f32 * 1.03;
        assert_close(quad[0].position.x, start);
        assert_close(quad[0].uv.x, rect.min().x);
        assert_close(quad[2].position.x, start + 1.03);
        assert_close(quad[2].uv.x, rect.max().x);
    }

    // A copy draws the variant of the point that starts its segment.
    let mut sprites = sprites;
    let alternate = sprites.add(0.0, 0.0, 100.0, 50.0, 100.0);
    let profile = ShapeProfile {
        angle_ranges: vec![range(-45.0, 45.0, 0, &[ground, alternate])],
        ..ShapeProfile::default()
    };
    let mut points = linear(&[[0.0, 0.0], [5.0, 0.0], [10.3, 0.0]]).open();
    points.styles[1].sprite_variant = 1;
    let mesh = sprites.build(&points, &settings, &profile);
    // Copies 0..=4 start before x = 5; copy 4 spans the joint, so it has
    // a third column there.
    assert_eq!(batch(&mesh, sprites.atlas(ground)).vertices.len(), 4 * 4 + 6);
    assert_eq!(batch(&mesh, sprites.atlas(alternate)).vertices.len(), 5 * 4);

    // Signed variants wrap within the same sprite list.
    points.styles[1].sprite_variant = -3;
    assert_eq!(sprites.build(&points, &settings, &profile), mesh);
}

#[test]
fn stretch_uv_uses_one_copy_per_run() {
    let mut sprites = Sprites::default();
    let ground = sprites.add(10.0, 0.0, 100.0, 50.0, 100.0);
    let profile = ShapeProfile {
        angle_ranges: vec![range(-45.0, 45.0, 0, &[ground])],
        ..ShapeProfile::default()
    };
    let settings = ShapeMeshSettings {
        stretch_uv: true,
        ..ShapeMeshSettings::default()
    };
    let mesh = sprites.build(&linear(&[[0.0, 0.0], [10.3, 0.0]]).open(), &settings, &profile);

    let strip = batch(&mesh, sprites.atlas(ground));
    assert_eq!(strip.vertices.len(), 4);
    assert_eq!(strip.indices.len(), 6);
    let rect = sprites.rect(ground);
    assert_close(strip.vertices[0].uv.x, rect.min().x);
    assert_close(strip.vertices[2].position.x, 10.3);
    assert_close(strip.vertices[2].uv.x, rect.max().x);
}

#[test]
fn tiling_keeps_the_mitred_strip_boundary_with_varying_height() {
    let mut sprites = Sprites::default();
    let ground = sprites.add(0.0, 0.0, 100.0, 50.0, 100.0);
    let profile = ShapeProfile {
        angle_ranges: vec![range(-180.0, 180.0, 0, &[ground])],
        ..ShapeProfile::default()
    };
    let mut points = linear(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]).open();
    points.styles[1].height = 3.0;
    points.styles[2].height = 2.0;
    let settings = ShapeMeshSettings::default();
    let tiled = sprites.build(&points, &settings, &profile);
    let stretched = sprites.build(
        &points,
        &ShapeMeshSettings {
            stretch_uv: true,
            ..settings
        },
        &profile,
    );
    let tiled = &batch(&tiled, sprites.atlas(ground)).vertices;
    let stretched = &batch(&stretched, sprites.atlas(ground)).vertices;
    assert_eq!(tiled.len(), 8 * 4);
    assert_eq!(stretched.len(), 3 * 2);

    // Every copy boundary lies on the same outer and inner edges as the
    // stretched strip, including the sides approaching the mitred joint.
    for copy in 0..8 {
        for column in 0..2 {
            let distance = (copy + column) as f32;
            let (segment, t) = if distance <= 4.0 {
                (0, distance / 4.0)
            } else {
                (1, (distance - 4.0) / 4.0)
            };
            for side in 0..2 {
                let a = stretched[segment * 2 + side].position;
                let b = stretched[(segment + 1) * 2 + side].position;
                let actual = tiled[copy * 4 + column * 2 + side].position;
                let expected = a.lerp(b, t);
                assert!(
                    actual.distance(expected) < EPSILON,
                    "copy {copy}, column {column}, side {side}: expected {expected}, got {actual}"
                );
            }
        }
    }
}

#[test]
fn empty_sprite_range_emits_no_edges() {
    let sprites = Sprites::default();
    let profile = ShapeProfile {
        angle_ranges: vec![range(-180.0, 180.0, 0, &[])],
        ..ShapeProfile::default()
    };
    let settings = ShapeMeshSettings::default();
    let mesh = sprites.build(&linear(&[[0.0, 0.0], [4.0, 0.0]]).open(), &settings, &profile);
    assert!(mesh.edge_batches.is_empty());
    assert!(mesh.is_empty());
}

#[test]
fn clockwise_segments_keep_their_starting_sprite_variants() {
    let mut sprites = Sprites::default();
    let variants: Vec<AssetId> = (0..4).map(|_| sprites.add(0.0, 0.0, 100.0, 50.0, 100.0)).collect();
    let profile = ShapeProfile {
        angle_ranges: vec![range(-180.0, 180.0, 0, &variants)],
        ..ShapeProfile::default()
    };
    let mut points = linear(&[[0.0, 0.0], [0.0, 4.0], [4.0, 4.0], [4.0, 0.0]]);
    for (variant, style) in points.styles.iter_mut().enumerate() {
        style.sprite_variant = variant as i32;
    }
    let mesh = sprites.build(&points, &ShapeMeshSettings::default(), &profile);
    // In the authored clockwise order, the left, top, right and bottom
    // segments start with variants 0, 1, 2 and 3 respectively.
    let expected = [
        Rect::from_min_max(Vector2::new(-0.25, -0.25), Vector2::new(0.25, 4.25)),
        Rect::from_min_max(Vector2::new(-0.25, 3.75), Vector2::new(4.25, 4.25)),
        Rect::from_min_max(Vector2::new(3.75, -0.25), Vector2::new(4.25, 4.25)),
        Rect::from_min_max(Vector2::new(-0.25, -0.25), Vector2::new(4.25, 0.25)),
    ];
    assert_eq!(mesh.edge_batches.len(), variants.len());
    for (sprite, expected) in variants.into_iter().zip(expected) {
        let strip = batch(&mesh, sprites.atlas(sprite));
        assert_eq!(strip.indices.len(), 4 * 6);
        assert_rect(span(&strip.vertices), expected);
    }
}

#[test]
fn convex_turn_above_threshold_places_an_outer_corner() {
    let SquareScene {
        sprites,
        profile,
        top,
        corner,
        ..
    } = square_scene();
    let mesh = sprites.build(&square(), &ShapeMeshSettings::default(), &profile);

    // The corner quad sits on the top-left point by its centred pivot and
    // draws after every edge batch.
    let last = mesh.edge_batches.last().expect("batches");
    assert_eq!(last.atlas, sprites.atlas(corner));
    assert_eq!(last.vertices.len(), 4);
    assert_rect(
        span(&last.vertices),
        Rect::from_min_max(Vector2::new(-0.5, 3.5), Vector2::new(0.5, 4.5)),
    );
    assert!(mesh.edge_batches.iter().all(|batch| batch.order <= last.order));
    // The top run stops at the quad's right edge.
    let top_batch = batch(&mesh, sprites.atlas(top));
    assert_close(span(&top_batch.vertices).min().x, 0.5);
    assert_eq!(mesh.bounds.min().x, -0.5);
    assert_eq!(mesh.bounds.max().y, 4.5);

    // A 90 degree turn under the threshold keeps the joint.
    let settings = ShapeMeshSettings {
        corner_angle_threshold: 95f32.to_radians(),
        ..ShapeMeshSettings::default()
    };
    let mesh = sprites.build(&square(), &settings, &profile);
    assert!(
        mesh.edge_batches
            .iter()
            .all(|batch| batch.atlas != sprites.atlas(corner))
    );
}

#[test]
fn corner_flag_off_keeps_the_joint() {
    let SquareScene {
        sprites,
        profile,
        top,
        corner,
        ..
    } = square_scene();
    let mut points = square();
    points.styles[3].corner = false;
    let mesh = sprites.build(&points, &ShapeMeshSettings::default(), &profile);

    assert!(
        mesh.edge_batches
            .iter()
            .all(|batch| batch.atlas != sprites.atlas(corner))
    );
    // The top run reaches the joint, mitred into the left side.
    let top_batch = batch(&mesh, sprites.atlas(top));
    assert_close(span(&top_batch.vertices).min().x, -0.25);
}

#[test]
fn open_shape_has_no_fill() {
    let mut sprites = Sprites::default();
    let ground = sprites.add(0.0, 0.0, 100.0, 50.0, 100.0);
    let mut profile = fill_only();
    profile.angle_ranges = vec![range(-45.0, 45.0, 0, &[ground])];
    let points = linear(&[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]);

    let mesh = sprites.build(&points.clone().open(), &ShapeMeshSettings::default(), &profile);
    assert!(mesh.fill_vertices.is_empty());
    assert!(mesh.fill_indices.is_empty());
    // The ground line still draws, facing up.
    let ground_batch = batch(&mesh, sprites.atlas(ground));
    assert!(!ground_batch.indices.is_empty());
    assert_close(span(&ground_batch.vertices).max().y, 0.25);

    // The same points closed have a fill.
    let closed = sprites.build(&points, &ShapeMeshSettings::default(), &profile);
    assert_eq!(closed.fill_indices.len(), 3);
}

#[test]
fn corners_sharing_an_atlas_draw_in_one_batch_after_the_edges() {
    let SquareScene {
        mut sprites,
        mut profile,
        top,
        wall,
        corner,
    } = square_scene();
    let shared = sprites.add(0.0, 0.0, 64.0, 64.0, 64.0);
    profile.corners = [
        (ShapeCornerKind::OuterBottomLeft, corner),
        (ShapeCornerKind::OuterBottomRight, shared),
        (ShapeCornerKind::OuterTopRight, shared),
    ]
    .map(|(kind, sprite)| ShapeCornerSprite {
        kind,
        sprite: Handle::new(sprite),
    })
    .to_vec();
    let mesh = sprites.build(&square(), &ShapeMeshSettings::default(), &profile);

    let atlases: Vec<_> = mesh.edge_batches.iter().map(|batch| batch.atlas).collect();
    assert_eq!(atlases, [top, wall, corner, shared].map(|sprite| sprites.atlas(sprite)));
    // One quad at the bottom-left point; the two right-hand quads share a batch.
    assert_eq!(mesh.edge_batches[2].vertices.len(), 4);
    assert_eq!(mesh.edge_batches[3].vertices.len(), 8);
}

#[test]
fn closed_strips_face_out_and_run_along_the_outline() {
    let SquareScene {
        sprites,
        profile,
        top,
        wall,
        ..
    } = square_scene();
    let mesh = sprites.build(&square(), &ShapeMeshSettings::default(), &profile);

    // Counterclockwise, the top side runs left and the left side runs down.
    // The corner cuts the top side's end and the left side's start, and the
    // bare right and bottom sides mitre nothing, so every vertex of a strip
    // carries its side's normal.
    for (sprite, normal, travel) in [(top, Vec2::Y, Vec2::NEG_X), (wall, Vec2::NEG_X, Vec2::NEG_Y)] {
        for vertex in &batch(&mesh, sprites.atlas(sprite)).vertices {
            assert!(vertex.bitangent.distance(normal) < EPSILON, "{vertex:?}");
            assert!(vertex.tangent.distance(travel) < EPSILON, "{vertex:?}");
        }
    }
}
