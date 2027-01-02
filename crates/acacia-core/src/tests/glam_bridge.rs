use alloc::string::ToString;
use alloc::vec;

use glam::{Affine2, IVec2, IVec3, Mat4, Quat, Vec2, Vec3, Vec4};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::engine::{ToGlam, ToScript, glam_slice, script_size, script_slice, unsigned_size};
use crate::{BVec2, BVec3, Matrix3x2, Matrix4x4, Quaternion, Vector2, Vector2Int, Vector3, Vector3Int, Vector4};

/// Both types store the same text, and the script type reads what glam wrote.
fn assert_stored_alike<S, G>(script: S, glam: G)
where
    S: Serialize + DeserializeOwned + PartialEq + core::fmt::Debug,
    G: Serialize,
{
    let mut tables = [toml::Table::new(), toml::Table::new()];
    tables[0].insert(
        "value".into(),
        toml::Value::try_from(&script).expect("the script type is stored"),
    );
    tables[1].insert(
        "value".into(),
        toml::Value::try_from(&glam).expect("the glam type is stored"),
    );
    assert_eq!(tables[0].to_string(), tables[1].to_string());
    let read: S = tables[1]["value"].clone().try_into().expect("what glam wrote is read");
    assert_eq!(read, script);
}

#[test]
fn every_type_goes_to_glam_and_back_and_is_stored_as_glam_is() {
    macro_rules! check {
        ($($script:expr => $glam:expr;)+) => {$(
            assert_eq!($script.to_glam(), $glam);
            assert_eq!($glam.to_script(), $script);
            assert_stored_alike($script, $glam);
        )+};
    }
    let columns: [f32; 16] = core::array::from_fn(|index| index as f32 + 1.0);
    let six = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    check! {
        Vector2::new(1.0, 2.0) => Vec2::new(1.0, 2.0);
        Vector3::new(1.0, 2.0, 3.0) => Vec3::new(1.0, 2.0, 3.0);
        Vector4::new(1.0, 2.0, 3.0, 4.0) => Vec4::new(1.0, 2.0, 3.0, 4.0);
        Vector2Int::new(1, -2) => IVec2::new(1, -2);
        Vector3Int::new(1, -2, 3) => IVec3::new(1, -2, 3);
        BVec2::new(true, false) => glam::BVec2::new(true, false);
        BVec3::new(true, false, true) => glam::BVec3::new(true, false, true);
        Quaternion::new(1.0, 2.0, 3.0, 4.0) => Quat::from_xyzw(1.0, 2.0, 3.0, 4.0);
        Matrix4x4::from_array(columns) => Mat4::from_cols_array(&columns);
        Matrix3x2::from_array(six) => Affine2::from_cols_array(&six);
    }
}

#[test]
fn a_sequence_of_another_length_is_refused() {
    for text in ["value = [1.0, 2.0]", "value = [1.0, 2.0, 3.0, 4.0]"] {
        let table: toml::Table = text.parse().expect("the text is TOML");
        assert!(table["value"].clone().try_into::<Vector3>().is_err(), "{text}");
    }
}

#[test]
fn a_matrix_moves_a_point_as_its_glam_counterpart_does() {
    let matrix = Matrix4x4::create_scale(Vector3::new(1.0, 2.0, 3.0))
        * Matrix4x4::create_rotation_y(0.3)
        * Matrix4x4::create_translation(Vector3::new(4.0, 5.0, 6.0));
    let point = Vector3::new(-1.0, 0.5, 2.0);
    let by_glam = matrix.to_glam().transform_point3(point.to_glam()).to_script();
    assert!(point.transform(matrix).distance(by_glam) < 1e-5);

    let flat = Matrix3x2::create_rotation(0.3) * Matrix3x2::create_translation(Vector2::new(4.0, 5.0));
    let point = Vector2::new(-1.0, 0.5);
    let by_glam = flat.to_glam().transform_point2(point.to_glam()).to_script();
    assert!(point.transform(flat).distance(by_glam) < 1e-6);
}

#[test]
fn slices_read_as_the_counterpart_without_a_copy() {
    let script = [Vector3::new(1.0, 2.0, 3.0), Vector3::new(4.0, 5.0, 6.0)];
    let glam = glam_slice(&script);
    assert_eq!(glam, [Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)]);
    assert_eq!(glam.as_ptr().cast::<Vector3>(), script.as_ptr());
    assert_eq!(script_slice::<Vector3>(glam), script);
    let cells = [IVec2::new(1, 2), IVec2::new(3, 4)];
    assert_eq!(
        script_slice::<Vector2Int>(&cells),
        [Vector2Int::new(1, 2), Vector2Int::new(3, 4)]
    );
}

#[test]
fn options_sequences_and_pairs_convert_what_they_hold() {
    assert_eq!(Some(Vector2::ONE).to_glam(), Some(Vec2::ONE));
    assert_eq!(None::<Vec3>.to_script(), None);
    assert_eq!([Vec2::X, Vec2::Y].to_script(), [Vector2::UNIT_X, Vector2::UNIT_Y]);
    assert_eq!([Vector2::UNIT_X].to_glam(), [Vec2::X]);
    assert_eq!(vec![Vec2::X, Vec2::Y].to_script(), [Vector2::UNIT_X, Vector2::UNIT_Y]);
    assert_eq!(vec![Vector2::UNIT_X].to_glam(), [Vec2::X]);
    assert_eq!((Vec2::X, Vec3::Y).to_script(), (Vector2::UNIT_X, Vector3::UNIT_Y));
    assert_eq!((Vector2::UNIT_X, Vector3::UNIT_Y).to_glam(), (Vec2::X, Vec3::Y));
}

#[test]
fn a_size_stays_within_what_both_sides_hold() {
    assert_eq!(unsigned_size(Vector2Int::new(16, 8)), [16, 8]);
    assert_eq!(unsigned_size(Vector2Int::new(-1, i32::MIN)), [0, 0]);
    assert_eq!(script_size([16, 8]), Vector2Int::new(16, 8));
    assert_eq!(script_size([u32::MAX, 0]), Vector2Int::new(i32::MAX, 0));
}
