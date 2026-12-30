use super::*;

#[test]
fn transform_2d_round_trips_flips_and_tint_and_rejects_bad_wire_values() {
    assert_eq!(Tilemap2DTransform::DIMENSION, TilemapDimension::D2);
    let transform = Tilemap2DTransform {
        flip_horizontal: true,
        flip_vertical: false,
        flip_diagonal: true,
        tint: 42,
    };
    let wire = transform.to_json();
    assert_eq!(
        wire,
        serde_json::json!({
            "flipHorizontal": true,
            "flipVertical": false,
            "flipDiagonal": true,
            "tint": 42,
        })
    );
    assert_eq!(Tilemap2DTransform::from_json(wire).unwrap(), transform);
    assert!(matches!(
        Tilemap2DTransform::from_json(serde_json::json!({
            "flipHorizontal": true,
            "flipVertical": false,
            "flipDiagonal": false,
            "tint": 256,
        })),
        Err(Tilemap2DTransformError::InvalidTransformJson(_))
    ));
    assert!(matches!(
        Tilemap2DTransform::from_json(serde_json::json!({
            "flipHorizontal": true,
            "flipVertical": false,
            "flipDiagonal": false,
            "tint": 0,
            "unexpected": 1,
        })),
        Err(Tilemap2DTransformError::InvalidTransformJson(_))
    ));
}
