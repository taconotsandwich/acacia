use acacia_environment::ffi::{acacia_environment_atmosphere_medium, FfiAtmosphere};
use acacia_environment::ffi_medium::*;
use acacia_environment::{Atmosphere, AtmosphereMedium};
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

fn vector(value: FfiVec3) -> Vec3 {
    Vec3::new(value.x, value.y, value.z)
}

#[test]
fn medium_queries_share_the_rust_model_without_a_world() {
    let native = AtmosphereMedium::EARTH;
    let mut medium = FfiAtmosphereMedium::from(native);
    assert_eq!(
        unsafe { acacia_environment_medium_earth(&mut medium) },
        StatusCode::Ok
    );
    assert_eq!(AtmosphereMedium::from(medium), native);
    let mut scalar = 0.0;
    for (query, expected) in [
        (
            acacia_environment_medium_rayleigh_density as unsafe extern "C" fn(_, _, _) -> _,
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
        assert_eq!(unsafe { query(&medium, 2.0, &mut scalar) }, StatusCode::Ok);
        assert_eq!(scalar, expected);
    }
    assert_eq!(
        unsafe { acacia_environment_medium_thickness(&medium, &mut scalar) },
        StatusCode::Ok
    );
    assert_eq!(scalar, native.thickness());
    let r = native.bottom_radius + 2.0;
    let mu = 0.5;
    for (query, expected) in [
        (
            acacia_environment_medium_distance_to_top as unsafe extern "C" fn(_, _, _, _) -> _,
            native.distance_to_top(r, mu),
        ),
        (
            acacia_environment_medium_distance_to_ground,
            native.distance_to_ground(r, mu),
        ),
    ] {
        assert_eq!(
            unsafe { query(&medium, r, mu, &mut scalar) },
            StatusCode::Ok
        );
        assert_eq!(scalar, expected);
    }
    let mut hit = 0;
    assert_eq!(
        unsafe { acacia_environment_medium_ray_hits_ground(&medium, r, -1.0, &mut hit) },
        StatusCode::Ok
    );
    assert_eq!(hit, 1);
    let mut output = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    for (query, expected) in [
        (
            acacia_environment_medium_optical_depth as unsafe extern "C" fn(_, _, _, _, _) -> _,
            native.optical_depth(r, mu, 10.0),
        ),
        (
            acacia_environment_medium_transmittance,
            native.transmittance(r, mu, 10.0),
        ),
    ] {
        assert_eq!(
            unsafe { query(&medium, r, mu, 10.0, &mut output) },
            StatusCode::Ok
        );
        assert_eq!(vector(output), expected);
    }
    assert_eq!(
        unsafe { acacia_environment_medium_transmittance_to_top(&medium, r, mu, &mut output) },
        StatusCode::Ok
    );
    assert_eq!(vector(output), native.transmittance_to_top(r, mu));
    let mut sample = FfiMediumSample::from(native.sample(0.0));
    assert_eq!(
        unsafe { acacia_environment_medium_sample(&medium, 2.0, &mut sample) },
        StatusCode::Ok
    );
    assert_eq!(sample, FfiMediumSample::from(native.sample(2.0)));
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
    let mut output = FfiAtmosphereMedium::from(AtmosphereMedium::EARTH);
    assert_eq!(
        unsafe { acacia_environment_atmosphere_medium(&data, &mut output) },
        StatusCode::Ok
    );
    assert_eq!(AtmosphereMedium::from(output), atmosphere.medium());
    data.haze = f32::INFINITY;
    let previous = output;
    assert_eq!(
        unsafe { acacia_environment_atmosphere_medium(&data, &mut output) },
        StatusCode::InvalidArgument
    );
    assert_eq!(output, previous);
}

#[test]
fn medium_queries_reject_null_pointers() {
    let medium = FfiAtmosphereMedium::from(AtmosphereMedium::EARTH);
    let mut output = 0.0;
    assert_eq!(
        unsafe { acacia_environment_medium_thickness(std::ptr::null(), &mut output) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_environment_medium_thickness(&medium, std::ptr::null_mut()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_environment_medium_earth(std::ptr::null_mut()) },
        StatusCode::InvalidArgument
    );
}

#[test]
fn reversed_medium_radii_are_rejected_without_unwinding_across_the_abi() {
    let mut medium = FfiAtmosphereMedium::from(AtmosphereMedium::EARTH);
    medium.top_radius = medium.bottom_radius - 1.0;
    let mut out = FfiVec3 {
        x: 0.3,
        y: 0.4,
        z: 0.5,
    };
    let unchanged = out;
    assert_eq!(
        unsafe {
            acacia_environment_medium_transmittance_to_top(
                &medium,
                medium.bottom_radius,
                1.0,
                &mut out,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(out, unchanged);
}
