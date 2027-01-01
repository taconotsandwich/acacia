use acacia_core::Vector3Int;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashSet;

use glam::{IVec3, Quat, Vec3};

use crate::{CellAxis, CellOrientation};

const FIXTURE: &str = include_str!("../fixtures/cell_orientations.txt");

fn all() -> Vec<CellOrientation> {
    (0..CellOrientation::COUNT as u8)
        .map(|index| CellOrientation::new(index).unwrap())
        .collect()
}

fn product(a: [[i32; 3]; 3], b: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn transpose(m: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

#[test]
fn orientation_table_is_the_rotation_group() {
    assert_eq!(CellOrientation::new(24), None);
    let all = all();
    let distinct: HashSet<_> = all.iter().map(|o| o.rows()).collect();
    assert_eq!(distinct.len(), 24);
    let identity = CellOrientation::IDENTITY.rows();
    for o in &all {
        let m = o.rows();
        assert_eq!(product(m, transpose(m)), identity, "{o:?} is orthonormal");
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        assert_eq!(det, 1, "{o:?} is a rotation, not a reflection");
        assert_eq!(*o * o.inverse(), CellOrientation::IDENTITY);
        assert_eq!(o.inverse() * *o, CellOrientation::IDENTITY);
        for b in &all {
            let ab = CellOrientation::from_rows(product(m, b.rows()));
            assert_eq!(ab, Some(*o * *b), "{o:?} * {b:?} stays in the table");
        }
    }
}

#[test]
fn orientation_table_matches_the_shared_fixture() {
    let rows: Vec<(u8, [[i32; 3]; 3])> = FIXTURE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let v: Vec<i32> = line.split_whitespace().map(|s| s.parse().unwrap()).collect();
            assert_eq!(v.len(), 10, "{line}");
            let m = std::array::from_fn(|r| std::array::from_fn(|c| v[1 + 3 * r + c]));
            (v[0] as u8, m)
        })
        .collect();
    assert_eq!(rows.len(), 24);
    for (index, m) in rows {
        assert_eq!(CellOrientation::new(index).unwrap().rows(), m, "row {index}");
    }

    let identity = CellOrientation::IDENTITY;
    assert_eq!(identity.rotate_x(1).rows(), [[1, 0, 0], [0, 0, -1], [0, 1, 0]]);
    assert_eq!(identity.rotate_y(1).rows(), [[0, 0, 1], [0, 1, 0], [-1, 0, 0]]);
    assert_eq!(identity.rotate_z(1).rows(), [[0, -1, 0], [1, 0, 0], [0, 0, 1]]);
    let tilts = [
        identity,
        identity.rotate_x(2),
        identity.rotate_z(-1),
        identity.rotate_z(1),
        identity.rotate_x(1),
        identity.rotate_x(-1),
    ];
    for (up, tilt) in CellAxis::ALL.iter().copied().zip(tilts) {
        for turns in 0..4u8 {
            let o = CellOrientation::from_up(up, turns).unwrap();
            assert_eq!(o.index(), up as u8 * 4 + turns);
            assert_eq!((o.up(), o.quarter_turns()), (up, turns));
            assert_eq!(o, tilt * identity.rotate_y(i32::from(turns)));
            assert_eq!(o.rotate(Vector3Int::UP), up.direction());
        }
    }
    assert_eq!(CellOrientation::from_up(CellAxis::NegativeZ, 4), None);
}

#[test]
fn from_rotation_snaps_to_the_nearest_orientation() {
    let wobble = Quat::from_axis_angle(Vec3::new(1.0, 2.0, 3.0).normalize(), 0.3);
    for o in all() {
        assert_eq!(CellOrientation::from_rotation(o.to_quaternion()), o);
        assert_eq!(
            CellOrientation::from_rotation((wobble * o.to_quaternion().to_glam()).to_script()),
            o
        );
        assert_eq!(
            CellOrientation::from_rotation((o.to_quaternion().to_glam() * wobble.inverse()).to_script()),
            o
        );
    }
    let identity = CellOrientation::IDENTITY;
    let degrees = |d: f32| Quat::from_rotation_y(d.to_radians());
    assert_eq!(CellOrientation::from_rotation(degrees(40.0).to_script()), identity);
    assert_eq!(
        CellOrientation::from_rotation(degrees(50.0).to_script()),
        identity.rotate_y(1)
    );
    assert_eq!(
        CellOrientation::from_rotation(degrees(-50.0).to_script()),
        identity.rotate_y(-1)
    );
    let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0);
    assert_eq!(CellOrientation::from_rotation(nan.to_script()), identity);
}

#[test]
fn turns_rotate_offsets_and_compose_like_matrices() {
    let identity = CellOrientation::IDENTITY;
    assert_eq!(identity.rotate_y(1).rotate(Vector3Int::RIGHT), -Vector3Int::FORWARD);
    assert_eq!(identity.rotate_x(1).rotate(Vector3Int::UP), Vector3Int::FORWARD);
    assert_eq!(identity.rotate_z(1).rotate(Vector3Int::RIGHT), Vector3Int::UP);
    let offset = IVec3::new(3, -5, 7);
    for a in all() {
        assert_eq!(a.rotate_x(4), a);
        assert_eq!(a.rotate_y(-1), a.rotate_y(3));
        assert_eq!(a.rotate_z(1).rotate_z(-1), a);
        let turned = a.rotate(offset.to_script());
        assert_eq!(a.to_mat3() * offset.as_vec3(), turned.to_glam().as_vec3());
        assert!((a.to_quaternion().to_glam() * offset.as_vec3()).abs_diff_eq(turned.to_glam().as_vec3(), 1e-5));
        for b in all() {
            assert_eq!(
                (a * b).rotate(offset.to_script()),
                a.rotate(b.rotate(offset.to_script()))
            );
        }
    }
    let half_turn = identity.rotate_x(2);
    assert_eq!(
        half_turn.rotate(Vector3Int::new(0, i32::MIN, 1)),
        Vector3Int::new(0, i32::MIN, -1)
    );
}
