use acacia_light2d::Light2DError;

use super::*;
use crate::ffi_types::FfiLight2DError;

fn reads(world: &mut World, set: impl FnOnce() -> StatusCode) -> (StatusCode, u8) {
    enter_world(world, |_| {
        let status = set();
        (status, acacia_light2d_last_error())
    })
    .expect("no world is bound")
}

#[test]
fn the_last_error_names_only_the_value_the_last_set_refused() {
    let mut world = setup_world();
    let entity = world.spawn();
    let bare = world.spawn();
    world.add_component(entity, PointLight2D::default());
    let data = encode_point(&PointLight2D::default());
    let refused = FfiPointLight2D { radius: 0.0, ..data };
    let set =
        |entity: acacia_core::Entity, data: Option<&FfiPointLight2D>| acacia_point_light2d_set(entity.into(), data);
    let radius = (StatusCode::InvalidArgument, FfiLight2DError::RADIUS_OUT_OF_RANGE.0);

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), radius);
    assert_eq!(acacia_light2d_last_error(), radius.1, "reading does not clear it");
    assert_eq!(reads(&mut world, || set(entity, Some(&data))), (StatusCode::Ok, 255));

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), radius);
    assert_eq!(
        reads(&mut world, || set(bare, Some(&refused))),
        (StatusCode::ComponentNotFound, 255)
    );

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), radius);
    assert_eq!(
        reads(&mut world, || set(entity, None)),
        (StatusCode::InvalidArgument, 255)
    );

    let bad_flag = FfiPointLight2D {
        casts_shadows: 2,
        ..data
    };
    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), radius);
    assert_eq!(
        reads(&mut world, || set(entity, Some(&bad_flag))),
        (StatusCode::InvalidArgument, 255)
    );

    let bad_cookie = FfiPointLight2D {
        cookie: FfiTextureRef {
            kind: 9,
            ..FfiTextureRef::default()
        },
        ..data
    };
    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), radius);
    assert_eq!(
        reads(&mut world, || set(entity, Some(&bad_cookie))),
        (StatusCode::InvalidArgument, 255)
    );
}

#[test]
fn every_error_crosses_as_the_byte_its_generated_twin_has() {
    for (error, twin) in [
        (Light2DError::ColorOutOfRange, FfiLight2DError::COLOR_OUT_OF_RANGE),
        (
            Light2DError::IntensityOutOfRange,
            FfiLight2DError::INTENSITY_OUT_OF_RANGE,
        ),
        (Light2DError::RadiusOutOfRange, FfiLight2DError::RADIUS_OUT_OF_RANGE),
        (Light2DError::FalloffOutOfRange, FfiLight2DError::FALLOFF_OUT_OF_RANGE),
        (
            Light2DError::DirectionOutOfRange,
            FfiLight2DError::DIRECTION_OUT_OF_RANGE,
        ),
        (Light2DError::DitherOutOfRange, FfiLight2DError::DITHER_OUT_OF_RANGE),
        (Light2DError::ShapeOutOfRange, FfiLight2DError::SHAPE_OUT_OF_RANGE),
        (
            Light2DError::ShadowStrengthOutOfRange,
            FfiLight2DError::SHADOW_STRENGTH_OUT_OF_RANGE,
        ),
        (
            Light2DError::ShadowSoftnessOutOfRange,
            FfiLight2DError::SHADOW_SOFTNESS_OUT_OF_RANGE,
        ),
        (
            Light2DError::SpotAngleOutOfRange,
            FfiLight2DError::SPOT_ANGLE_OUT_OF_RANGE,
        ),
        (
            Light2DError::InnerAngleExceedsOuter,
            FfiLight2DError::INNER_ANGLE_EXCEEDS_OUTER,
        ),
    ] {
        assert_eq!(error as u8, twin.0, "{error:?}");
    }
}
