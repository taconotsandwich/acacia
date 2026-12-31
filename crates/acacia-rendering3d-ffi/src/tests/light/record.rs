use acacia_ecs::World;
use acacia_light3d::{PointLight3D, SpotLight3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::ffi_types::{FfiLight3DError, FfiPointLight3D, FfiSpotLight3D};
use crate::light::component::{encode_point, encode_spot};

fn reads(world: &mut World, set: impl FnOnce() -> StatusCode) -> (StatusCode, u8) {
    enter_world(world, |_| {
        let status = set();
        (status, acacia_light3d_last_error())
    })
    .expect("no world is bound")
}

#[test]
fn the_last_error_names_only_the_value_the_last_set_refused() {
    let mut world = World::new();
    world.register_component::<PointLight3D>("PointLight3D");
    let entity = world.spawn();
    let bare = world.spawn();
    world.add_component(entity, PointLight3D::default());
    let data = encode_point(&PointLight3D::default());
    let refused = FfiPointLight3D { range: 0.0, ..data };
    let undefined = FfiPointLight3D {
        casts_shadows: 2,
        ..data
    };
    let set = |entity: acacia_core::Entity, data: Option<&FfiPointLight3D>| {
        crate::light::acacia_point_light3d_set(entity.into(), data)
    };
    let range = (StatusCode::InvalidArgument, FfiLight3DError::RANGE_OUT_OF_RANGE.0);

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), range);
    assert_eq!(acacia_light3d_last_error(), range.1, "reading does not clear it");
    assert_eq!(
        reads(&mut world, || set(entity, Some(&undefined))),
        (StatusCode::InvalidArgument, 255)
    );
    assert_eq!(peek_last_error(), "light shadow flags must be 0 or 1");

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), range);
    assert_eq!(reads(&mut world, || set(entity, Some(&data))), (StatusCode::Ok, 255));

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), range);
    assert_eq!(
        reads(&mut world, || set(bare, Some(&refused))),
        (StatusCode::ComponentNotFound, 255)
    );

    assert_eq!(reads(&mut world, || set(entity, Some(&refused))), range);
    assert_eq!(
        reads(&mut world, || set(entity, None)),
        (StatusCode::InvalidArgument, 255)
    );
}

#[test]
fn every_error_crosses_as_the_byte_its_generated_twin_has() {
    for (error, twin) in [
        (Light3DError::ColorOutOfRange, FfiLight3DError::COLOR_OUT_OF_RANGE),
        (
            Light3DError::IntensityOutOfRange,
            FfiLight3DError::INTENSITY_OUT_OF_RANGE,
        ),
        (Light3DError::RangeOutOfRange, FfiLight3DError::RANGE_OUT_OF_RANGE),
        (
            Light3DError::SourceRadiusOutOfRange,
            FfiLight3DError::SOURCE_RADIUS_OUT_OF_RANGE,
        ),
        (
            Light3DError::ShadowResolutionOutOfRange,
            FfiLight3DError::SHADOW_RESOLUTION_OUT_OF_RANGE,
        ),
        (
            Light3DError::AngularDiameterOutOfRange,
            FfiLight3DError::ANGULAR_DIAMETER_OUT_OF_RANGE,
        ),
        (
            Light3DError::SpotAngleOutOfRange,
            FfiLight3DError::SPOT_ANGLE_OUT_OF_RANGE,
        ),
        (
            Light3DError::InnerAngleExceedsOuter,
            FfiLight3DError::INNER_ANGLE_EXCEEDS_OUTER,
        ),
        (Light3DError::SizeOutOfRange, FfiLight3DError::SIZE_OUT_OF_RANGE),
        (Light3DError::RadiusOutOfRange, FfiLight3DError::RADIUS_OUT_OF_RANGE),
        (Light3DError::CenterOutOfRange, FfiLight3DError::CENTER_OUT_OF_RANGE),
        (
            Light3DError::BlendDistanceOutOfRange,
            FfiLight3DError::BLEND_DISTANCE_OUT_OF_RANGE,
        ),
        (Light3DError::SpacingOutOfRange, FfiLight3DError::SPACING_OUT_OF_RANGE),
        (Light3DError::NotRealtimeProbe, FfiLight3DError::NOT_REALTIME_PROBE),
        (
            Light3DError::MissingReflectionProbe,
            FfiLight3DError::MISSING_REFLECTION_PROBE,
        ),
        (
            Light3DError::MissingReflectionProbeRequests,
            FfiLight3DError::MISSING_REFLECTION_PROBE_REQUESTS,
        ),
        (
            Light3DError::ColorTemperatureOutOfRange,
            FfiLight3DError::COLOR_TEMPERATURE_OUT_OF_RANGE,
        ),
        (
            Light3DError::VolumetricIntensityOutOfRange,
            FfiLight3DError::VOLUMETRIC_INTENSITY_OUT_OF_RANGE,
        ),
        (
            Light3DError::ShadowBiasOutOfRange,
            FfiLight3DError::SHADOW_BIAS_OUT_OF_RANGE,
        ),
        (
            Light3DError::CookieSizeOutOfRange,
            FfiLight3DError::COOKIE_SIZE_OUT_OF_RANGE,
        ),
    ] {
        assert_eq!(error as u8, twin.0, "{error:?}");
    }
}

/// The builders keep the inner angle at or below the outer one, whichever is
/// set first, and the default cone must not decide which records decode.
#[test]
fn a_spot_record_takes_cones_narrower_and_wider_than_the_default() {
    let mut world = World::new();
    world.register_component::<SpotLight3D>("SpotLight3D");
    let entity = world.spawn();
    world.add_component(entity, SpotLight3D::default());
    for (inner_angle, outer_angle) in [(0.05, 0.1), (1.0, 1.2), (0.0, 0.0)] {
        let data = FfiSpotLight3D {
            inner_angle,
            outer_angle,
            ..encode_spot(&SpotLight3D::default())
        };
        assert_eq!(
            reads(&mut world, || crate::light::acacia_spot_light3d_set(
                entity.into(),
                Some(&data)
            )),
            (StatusCode::Ok, 255)
        );
        let light = world.get_component::<SpotLight3D>(entity).unwrap();
        assert_eq!((light.inner_angle(), light.outer_angle()), (inner_angle, outer_angle));
    }
}
