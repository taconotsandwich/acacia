use super::*;

fn shape() -> RibbonShape {
    RibbonShape {
        start_width: 1.0,
        end_width: 1.0,
        start_color: [1.0; 4],
        end_color: [1.0; 4],
        transform_z: Vec3::Z,
        alignment: LineAlignment::View,
        texture_mode: TextureMode::Stretch,
        corner_vertices: 0,
        end_cap_vertices: 0,
        closed: false,
    }
}

fn built(positions: &[Vec3], shape: RibbonShape) -> LineRibbon {
    let mut ribbon = LineRibbon::default();
    ribbon.rebuild(positions, shape);
    ribbon
}

fn square() -> [Vec3; 4] {
    [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ]
}

#[test]
fn gpu_layouts_match_the_shader() {
    // ribbon.wgsl reads LineParams as 32 bytes and each point as nine floats.
    assert_eq!(size_of::<LineParams>(), 32);
    assert_eq!(size_of::<LinePoint>(), 36);
    let mut bytes = Vec::new();
    built(&square(), shape()).extend_gpu_bytes(&mut bytes);
    assert_eq!(bytes.len(), 32 + 4 * 36);
}

#[test]
fn gpu_bytes_are_the_params_then_nine_floats_a_point() {
    let ribbon = built(
        &[Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0)],
        RibbonShape {
            start_width: 1.0,
            end_width: 3.0,
            start_color: [0.0, 0.0, 0.0, 1.0],
            end_color: [1.0, 0.5, 0.25, 1.0],
            ..shape()
        },
    );
    let mut bytes = Vec::new();
    ribbon.extend_gpu_bytes(&mut bytes);
    let (chunks, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty());
    let words: Vec<u32> = chunks.iter().copied().map(u32::from_ne_bytes).collect();

    let float = |values: &[f32]| values.iter().map(|value| value.to_bits()).collect::<Vec<_>>();
    // transform_z, total_length, then point_count, corner and cap sections
    // and flags.
    let mut expected = float(&[0.0, 0.0, 1.0, 2.0]);
    expected.extend([2, 0, 0, 0]);
    // Position, width, colour and distance of each point.
    expected.extend(float(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]));
    expected.extend(float(&[0.0, 2.0, 0.0, 3.0, 1.0, 0.5, 0.25, 1.0, 2.0]));
    assert_eq!(words, expected);
}

#[test]
fn vertex_count_covers_quads_corners_and_caps() {
    let two = [Vec3::ZERO, Vec3::X];
    let three = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0)];
    let cases = [
        (&two[..], shape(), 6),
        (&three[..], shape(), 12),
        (
            &three[..],
            RibbonShape {
                corner_vertices: 1,
                ..shape()
            },
            24,
        ),
        (
            &two[..],
            RibbonShape {
                end_cap_vertices: 3,
                ..shape()
            },
            6 + 2 * 3 * 4,
        ),
        (
            &square()[..],
            RibbonShape {
                closed: true,
                ..shape()
            },
            24,
        ),
        (
            &square()[..],
            RibbonShape {
                closed: true,
                corner_vertices: 1,
                end_cap_vertices: 3,
                ..shape()
            },
            72,
        ),
    ];
    for (positions, shape, expected) in cases {
        assert_eq!(
            built(positions, shape).vertex_count(),
            expected,
            "{shape:?} over {} points",
            positions.len()
        );
    }
}

#[test]
fn fewer_than_two_points_draw_nothing() {
    for positions in [&[][..], &[Vec3::ONE][..]] {
        let ribbon = built(positions, shape());
        assert!(ribbon.is_empty());
        assert_eq!(ribbon.vertex_count(), 0);
        assert_eq!(ribbon.center(), None);
    }
}

#[test]
fn width_and_colour_run_along_the_open_length() {
    let positions = [Vec3::ZERO, Vec3::X, Vec3::new(4.0, 0.0, 0.0)];
    let ribbon = built(
        &positions,
        RibbonShape {
            start_width: 2.0,
            end_width: -2.0,
            start_color: [0.0, 0.25, 0.5, 1.0],
            end_color: [1.0, 0.25, 0.0, 0.0],
            closed: true,
            ..shape()
        },
    );
    let points = &ribbon.points;
    let distances: Vec<f32> = points.iter().map(|point| point.distance).collect();
    let widths: Vec<f32> = points.iter().map(|point| point.width).collect();
    assert_eq!(distances, [0.0, 1.0, 4.0]);
    // A closed line still blends over its open length, and never turns a
    // width negative.
    assert_eq!(widths, [2.0, 1.0, 0.0]);
    assert_eq!(points[0].color, [0.0, 0.25, 0.5, 1.0]);
    assert_eq!(points[1].color, [0.25, 0.25, 0.375, 0.75]);
    assert_eq!(points[2].color, [1.0, 0.25, 0.0, 0.0]);
    assert_eq!(ribbon.params.total_length, 8.0);
}

#[test]
fn zero_length_ribbon_keeps_start_width_and_colour() {
    let ribbon = built(
        &[Vec3::ONE, Vec3::ONE],
        RibbonShape {
            start_width: 2.0,
            end_width: 4.0,
            start_color: [0.25, 0.5, 0.75, 1.0],
            end_color: [1.0, 0.0, 0.0, 0.0],
            ..shape()
        },
    );
    assert_eq!(ribbon.params.total_length, 0.0);
    assert_eq!(ribbon.points.len(), 2);
    for point in &ribbon.points {
        assert_eq!(point.width, 2.0);
        assert_eq!(point.color, [0.25, 0.5, 0.75, 1.0]);
    }
}

#[test]
fn authored_colours_reach_the_gpu_unchanged() {
    let authored = [0.05, 0.55, 0.65, 0.75];
    let ribbon = built(
        &square(),
        RibbonShape {
            start_color: authored,
            end_color: authored,
            ..shape()
        },
    );
    assert!(ribbon.points.iter().all(|point| point.color == authored));
}

#[test]
fn params_carry_the_shape() {
    let ribbon = built(
        &square(),
        RibbonShape {
            transform_z: Vec3::Y,
            alignment: LineAlignment::TransformZ,
            texture_mode: TextureMode::DistributePerSegment,
            corner_vertices: 200,
            end_cap_vertices: 200,
            ..shape()
        },
    );
    // ribbon.wgsl reads bit 0 as TransformZ alignment, bits 1 and 2 as the
    // texture mode and bit 3 as a closed loop, and bounds fans at 64.
    assert_eq!(
        ribbon.params,
        LineParams {
            transform_z: [0.0, 1.0, 0.0],
            total_length: 3.0,
            point_count: 4,
            corner_vertices: 64,
            end_cap_vertices: 64,
            flags: 0b0101,
        }
    );
    let tiled = built(
        &square(),
        RibbonShape {
            texture_mode: TextureMode::Tile,
            ..shape()
        },
    );
    assert_eq!(tiled.params.flags, 0b0010);
}

#[test]
fn a_closed_loop_has_no_caps_and_needs_three_points() {
    let capped = RibbonShape {
        closed: true,
        end_cap_vertices: 4,
        ..shape()
    };
    let looped = built(&square(), capped);
    assert_eq!(looped.params.end_cap_vertices, 0);
    assert_eq!(looped.params.flags, 0b1000);
    assert_eq!(looped.params.total_length, 4.0);

    let pair = built(&[Vec3::ZERO, Vec3::X], capped);
    assert_eq!(pair.params.end_cap_vertices, 4);
    assert_eq!(pair.params.flags, 0);
    assert_eq!(pair.params.total_length, 1.0);
}

#[test]
fn built_from_tracks_positions_and_shape() {
    let positions = square();
    let ribbon = built(&positions, shape());
    assert!(ribbon.built_from(&positions, &shape()));
    assert!(!ribbon.built_from(&positions[..3], &shape()));

    let mut moved = positions;
    moved[2].z = 0.5;
    assert!(!ribbon.built_from(&moved, &shape()));
    let wider = RibbonShape {
        end_width: 2.0,
        ..shape()
    };
    assert!(!ribbon.built_from(&positions, &wider));

    let empty = built(&[Vec3::ONE], shape());
    assert!(empty.built_from(&[], &shape()));
    assert!(!LineRibbon::default().built_from(&[], &shape()));
}

#[test]
fn every_rebuild_and_clear_takes_a_new_revision() {
    let mut ribbon = built(&square(), shape());
    let first = ribbon.revision();
    ribbon.rebuild(&square(), shape());
    let second = ribbon.revision();
    ribbon.clear();
    let cleared = ribbon.revision();
    assert!(first != second && second != cleared && first != cleared);
    assert!(ribbon.is_empty());
    assert_eq!(ribbon.params, LineParams::default());
    // Another component's ribbon never takes a revision this one had.
    assert!(![first, second, cleared].contains(&built(&square(), shape()).revision()));
}

#[test]
fn center_is_the_average_point() {
    let ribbon = built(&square(), shape());
    assert_eq!(ribbon.center(), Some(Vec3::new(0.5, 0.5, 0.0)));
}
