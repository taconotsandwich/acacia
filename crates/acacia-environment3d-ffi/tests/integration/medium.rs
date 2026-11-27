use acacia_environment::{Atmosphere, AtmosphereMedium};
use acacia_environment3d_ffi::{
    FfiAtmosphere, FfiAtmosphereMedium, FfiMediumSample, acacia_environment_atmosphere_medium,
    acacia_environment_medium_distance_to_ground, acacia_environment_medium_distance_to_top,
    acacia_environment_medium_earth, acacia_environment_medium_mie_density,
    acacia_environment_medium_optical_depth, acacia_environment_medium_ozone_density,
    acacia_environment_medium_ray_hits_ground, acacia_environment_medium_rayleigh_density,
    acacia_environment_medium_sample, acacia_environment_medium_thickness,
    acacia_environment_medium_transmittance, acacia_environment_medium_transmittance_to_top,
    acacia_environment_mie_phase, acacia_environment_rayleigh_phase,
};
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

type Medium<'a> = In<'a, FfiAtmosphereMedium>;
type AltitudeQuery = extern "C" fn(Medium<'_>, f32, Out<'_, f32>) -> StatusCode;
type RayQuery = extern "C" fn(Medium<'_>, f32, f32, Out<'_, f32>) -> StatusCode;
type SegmentQuery = extern "C" fn(Medium<'_>, f32, f32, f32, Out<'_, FfiVec3>) -> StatusCode;

/// A vector no query writes: every queried vector is non-negative.
const NEGATIVE: FfiVec3 = FfiVec3 {
    x: -1.0,
    y: -1.0,
    z: -1.0,
};

fn vector(value: FfiVec3) -> Vec3 {
    Vec3::new(value.x, value.y, value.z)
}

/// A medium no query writes: its top lies below its ground.
fn blank_medium() -> FfiAtmosphereMedium {
    FfiAtmosphereMedium {
        top_radius: 0.0,
        ..FfiAtmosphereMedium::from(AtmosphereMedium::EARTH)
    }
}

/// What `query` wrote over `before`, or the status it failed with.
fn queried<T: Copy>(
    before: T,
    query: impl FnOnce(Out<'_, T>) -> StatusCode,
) -> Result<T, StatusCode> {
    match after_query(before, query) {
        (StatusCode::Ok, value) => Ok(value),
        (status, _) => Err(status),
    }
}

/// The output after a query ran against one that already held `before`.
fn after_query<T: Copy>(
    before: T,
    query: impl FnOnce(Out<'_, T>) -> StatusCode,
) -> (StatusCode, T) {
    let mut out = before;
    let status = query(Out::from(&mut out));
    (status, out)
}

#[test]
fn medium_queries_share_the_rust_model_without_a_world() {
    let native = AtmosphereMedium::EARTH;
    let medium = queried(
        blank_medium(),
        (|out| acacia_environment_medium_earth(out))
            as for<'out> fn(Out<'out, FfiAtmosphereMedium>) -> StatusCode,
    )
    .unwrap();
    assert_eq!(AtmosphereMedium::from(medium), native);
    for (query, expected) in [
        (
            acacia_environment_medium_rayleigh_density as AltitudeQuery,
            native.rayleigh_density(2.0),
        ),
        (
            acacia_environment_medium_mie_density,
            native.mie_density(2.0),
        ),
        (
            acacia_environment_medium_ozone_density,
            native.ozone_density(2.0),
        ),
    ] {
        assert_eq!(
            queried(-1.0, |out| query(Some(&medium), 2.0, out)),
            Ok(expected)
        );
    }
    assert_eq!(
        queried(-1.0, |out| acacia_environment_medium_thickness(
            Some(&medium),
            out
        )),
        Ok(native.thickness())
    );
    let r = native.bottom_radius + 2.0;
    let mu = 0.5;
    for (query, expected) in [
        (
            acacia_environment_medium_distance_to_top as RayQuery,
            native.distance_to_top(r, mu),
        ),
        (
            acacia_environment_medium_distance_to_ground,
            native.distance_to_ground(r, mu),
        ),
    ] {
        assert_eq!(
            queried(-1.0, |out| query(Some(&medium), r, mu, out)),
            Ok(expected)
        );
    }
    assert_eq!(
        queried(0, |out| acacia_environment_medium_ray_hits_ground(
            Some(&medium),
            r,
            -1.0,
            out
        )),
        Ok(1)
    );
    for (query, expected) in [
        (
            acacia_environment_medium_optical_depth as SegmentQuery,
            native.optical_depth(r, mu, 10.0),
        ),
        (
            acacia_environment_medium_transmittance,
            native.transmittance(r, mu, 10.0),
        ),
    ] {
        let output = queried(NEGATIVE, |out| query(Some(&medium), r, mu, 10.0, out)).unwrap();
        assert_eq!(vector(output), expected);
    }
    let output = queried(NEGATIVE, |out| {
        acacia_environment_medium_transmittance_to_top(Some(&medium), r, mu, out)
    })
    .unwrap();
    assert_eq!(vector(output), native.transmittance_to_top(r, mu));
    assert_eq!(
        queried(
            FfiMediumSample {
                rayleigh_scattering: NEGATIVE,
                mie_scattering: NEGATIVE,
                extinction: NEGATIVE,
            },
            |out| acacia_environment_medium_sample(Some(&medium), 2.0, out)
        ),
        Ok(FfiMediumSample::from(native.sample(2.0)))
    );
    assert_eq!(
        acacia_environment_rayleigh_phase(0.3),
        acacia_environment::rayleigh_phase(0.3)
    );
    assert_eq!(
        acacia_environment_mie_phase(1.0, 0.9999),
        acacia_environment::mie_phase(1.0, 0.9999)
    );
}

#[test]
fn authored_medium_queries_validate_and_use_the_authored_fields() {
    let atmosphere = Atmosphere {
        haze: 4.0,
        ..Atmosphere::default()
    };
    let mut data = FfiAtmosphere::from(&atmosphere);
    let output = queried(blank_medium(), |out| {
        acacia_environment_atmosphere_medium(Some(&data), out)
    })
    .unwrap();
    assert_eq!(AtmosphereMedium::from(output), atmosphere.medium());
    data.haze = f32::INFINITY;
    assert_eq!(
        after_query(output, |out| acacia_environment_atmosphere_medium(
            Some(&data),
            out
        )),
        (StatusCode::InvalidArgument, output)
    );
}

#[test]
fn medium_queries_reject_null_pointers() {
    let medium = FfiAtmosphereMedium::from(AtmosphereMedium::EARTH);
    assert_eq!(
        queried(-1.0, |out| acacia_environment_medium_thickness(None, out)),
        Err(StatusCode::InvalidArgument)
    );
    assert_eq!(peek_last_error(), "data: null pointer");
    assert_eq!(
        acacia_environment_medium_thickness(Some(&medium), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    assert_eq!(
        acacia_environment_medium_earth(Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    assert_eq!(
        queried(blank_medium(), |out| acacia_environment_atmosphere_medium(
            None, out
        )),
        Err(StatusCode::InvalidArgument)
    );
    assert_eq!(peek_last_error(), "data: null pointer");
}

#[test]
fn reversed_medium_radii_are_rejected_without_unwinding_across_the_abi() {
    let mut medium = FfiAtmosphereMedium::from(AtmosphereMedium::EARTH);
    medium.top_radius = medium.bottom_radius - 1.0;
    let unchanged = FfiVec3 {
        x: 0.3,
        y: 0.4,
        z: 0.5,
    };
    assert_eq!(
        after_query(unchanged, |out| {
            acacia_environment_medium_transmittance_to_top(
                Some(&medium),
                medium.bottom_radius,
                1.0,
                out,
            )
        }),
        (StatusCode::InvalidArgument, unchanged)
    );
}
