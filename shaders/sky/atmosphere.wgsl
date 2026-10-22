// sky/atmosphere.wgsl - The planet's atmosphere as a participating medium,
// the GPU twin of acacia-environment's CPU model. Distances are kilometres
// and coefficients per kilometre. A point is described by `r`, its distance
// from the planet's centre, and `mu`, the cosine of the angle between the
// direction and the local zenith.

#import "../common/constants.wgsl"

// Matches `GpuAtmosphere` in acacia-environment's atmosphere_luts/gpu.rs.
struct Atmosphere {
    rayleigh_scattering: vec3<f32>,
    bottom_radius: f32,
    mie_scattering: vec3<f32>,
    top_radius: f32,
    mie_absorption: vec3<f32>,
    rayleigh_scale_height: f32,
    ozone_absorption: vec3<f32>,
    mie_scale_height: f32,
    ground_albedo: vec3<f32>,
    mie_anisotropy: f32,
    ozone_peak_altitude: f32,
    ozone_half_width: f32,
    _pad: vec2<f32>,
};

const TRANSMITTANCE_LUT_SIZE: vec2<f32> = vec2<f32>(256.0, 64.0);
const MULTISCATTERING_LUT_SIZE: vec2<f32> = vec2<f32>(32.0, 32.0);

struct MediumSample {
    scattering: vec3<f32>,
    extinction: vec3<f32>,
};

// Scattering and extinction at `altitude` km above the ground; altitudes
// below the ground read as the ground.
fn atmosphere_sample(a: Atmosphere, altitude: f32) -> MediumSample {
    let height = max(altitude, 0.0);
    let rayleigh = a.rayleigh_scattering * exp(-height / a.rayleigh_scale_height);
    let mie_density = exp(-height / a.mie_scale_height);
    var ozone = 0.0;
    if a.ozone_half_width > 0.0 {
        ozone = max(1.0 - abs(altitude - a.ozone_peak_altitude) / a.ozone_half_width, 0.0);
    }
    let mie = a.mie_scattering * mie_density;
    var medium: MediumSample;
    medium.scattering = rayleigh + mie;
    medium.extinction = rayleigh + mie + a.mie_absorption * mie_density
        + a.ozone_absorption * ozone;
    return medium;
}

fn atmosphere_ray_hits_ground(a: Atmosphere, r: f32, mu: f32) -> bool {
    return mu < 0.0 && r * r * (mu * mu - 1.0) + a.bottom_radius * a.bottom_radius >= 0.0;
}

fn atmosphere_distance_to_top(a: Atmosphere, r: f32, mu: f32) -> f32 {
    let discriminant = r * r * (mu * mu - 1.0) + a.top_radius * a.top_radius;
    return max(-r * mu + sqrt(max(discriminant, 0.0)), 0.0);
}

fn atmosphere_distance_to_ground(a: Atmosphere, r: f32, mu: f32) -> f32 {
    let discriminant = r * r * (mu * mu - 1.0) + a.bottom_radius * a.bottom_radius;
    return max(-r * mu - sqrt(max(discriminant, 0.0)), 0.0);
}

// Altitude `t` km along the ray from radius `r` with zenith cosine `mu`,
// written as a difference of squares over a sum so it keeps its precision
// near the ground in f32.
fn atmosphere_altitude_along(a: Atmosphere, r: f32, mu: f32, t: f32) -> f32 {
    let bottom = a.bottom_radius;
    let radius = sqrt(max(t * t + 2.0 * r * mu * t + r * r, 0.0));
    return ((r - bottom) * (r + bottom) + t * (t + 2.0 * r * mu)) / (radius + bottom);
}

// The texture coordinate of a lookup table's unit parameter, so the table's
// first and last texels hold its ends exactly.
fn atmosphere_lut_uv(unit: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    return (unit * (size - 1.0) + 0.5) / size;
}

// The unit parameter a lookup table's texel at `position` holds.
fn atmosphere_lut_unit(position: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    return (position - 0.5) / (size - 1.0);
}

// The (r, mu) a transmittance texel holds (Bruneton 2017): the distance to
// the top of the atmosphere along x and the horizon distance along y, so
// the rays that graze the horizon get most of the texels.
fn atmosphere_transmittance_r_mu(a: Atmosphere, unit: vec2<f32>) -> vec2<f32> {
    let bottom = a.bottom_radius;
    let horizon = sqrt((a.top_radius - bottom) * (a.top_radius + bottom));
    let rho = horizon * unit.y;
    let r = sqrt(rho * rho + bottom * bottom);
    let d_min = a.top_radius - r;
    let d_max = rho + horizon;
    let d = d_min + unit.x * (d_max - d_min);
    var mu = 1.0;
    if d > 0.0 {
        mu = clamp((horizon * horizon - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
    }
    return vec2<f32>(r, mu);
}

fn atmosphere_transmittance_uv(a: Atmosphere, r_in: f32, mu: f32) -> vec2<f32> {
    let bottom = a.bottom_radius;
    let r = clamp(r_in, bottom, a.top_radius);
    let horizon = sqrt((a.top_radius - bottom) * (a.top_radius + bottom));
    let rho = sqrt(max((r - bottom) * (r + bottom), 0.0));
    let d = atmosphere_distance_to_top(a, r, mu);
    let d_min = a.top_radius - r;
    let d_max = rho + horizon;
    let unit = vec2<f32>((d - d_min) / (d_max - d_min), rho / horizon);
    return atmosphere_lut_uv(clamp(unit, vec2<f32>(0.0), vec2<f32>(1.0)), TRANSMITTANCE_LUT_SIZE);
}

// The radius a multi-scattering texel row holds: its altitude spans the
// atmosphere, kept a little off the ground so a ray does not start in it.
fn atmosphere_multiscattering_radius(a: Atmosphere, v: f32) -> f32 {
    let thickness = a.top_radius - a.bottom_radius;
    return a.bottom_radius + max(v * thickness, min(0.01, 0.5 * thickness));
}

// What a step of `dt` km through a homogeneous slab adds of a source term,
// already attenuated by the slab itself.
fn atmosphere_integrate_step(
    source: vec3<f32>,
    extinction: vec3<f32>,
    step_transmittance: vec3<f32>,
    dt: f32,
) -> vec3<f32> {
    let thin = extinction * dt < vec3<f32>(1e-4);
    let thick = (source - source * step_transmittance) / max(extinction, vec3<f32>(1e-20));
    return select(thick, source * dt, thin);
}
