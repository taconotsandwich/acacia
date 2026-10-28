#import "ray.wgsl"
#import "interval.wgsl"

struct CloudTemporal {
    previous_view_projection: mat4x4<f32>,
    previous_inverse: mat4x4<f32>,
    wind_exposure: vec4<f32>,
    layer: vec4<f32>,
    jitter: vec2<f32>,
    depth_jitter: vec2<u32>,
    control: vec4<u32>,
    output_size: vec4<u32>,
};

struct CloudColumn {
    transport: vec4<f32>,
    position: vec3<f32>,
    radius: f32,
    valid: bool,
};

fn cloud_clear() -> CloudColumn {
    return CloudColumn(vec4<f32>(0.0, 0.0, 0.0, 1.0), vec3<f32>(0.0), -2.0, true);
}

fn cloud_missing() -> CloudColumn {
    var column = cloud_clear();
    column.radius = -1.0;
    column.valid = false;
    return column;
}

fn cloud_nonempty(column: CloudColumn) -> bool {
    return column.transport.a < 1.0 || any(column.transport.rgb > vec3<f32>(0.0));
}

fn cloud_mix(a: CloudColumn, b: CloudColumn, weight: f32, retain_anchor: bool) -> CloudColumn {
    let opacity = mix(1.0 - a.transport.a, 1.0 - b.transport.a, weight);
    let radiance = clamp(mix(a.transport.rgb, b.transport.rgb, weight), vec3<f32>(0.0), vec3<f32>(65504.0));
    if opacity <= 0.0 && all(radiance == vec3<f32>(0.0)) { return cloud_clear(); }
    let wa = (1.0 - weight) * select(0.0, max(1.0 - a.transport.a, 1.0e-6), cloud_nonempty(a));
    let wb = weight * select(0.0, max(1.0 - b.transport.a, 1.0e-6), cloud_nonempty(b));
    var position = (a.position * wa + b.position * wb) / max(wa + wb, 1.0e-30);
    // A retained temporal anchor avoids accumulating centroid total variation.
    // Spatial reconstruction still uses its weighted representative position.
    if retain_anchor && wa > 0.0 { position = a.position; }
    var radius = 0.0;
    if wa > 0.0 {
        radius = a.radius;
        if !retain_anchor {
            radius += distance(a.position, position);
            radius = bitcast<f32>(bitcast<u32>(radius) + 2u);
        }
    }
    if wb > 0.0 {
        let candidate = b.radius + distance(b.position, position);
        radius = max(radius, bitcast<f32>(bitcast<u32>(candidate) + 2u));
    }
    // Union every contributing segment without re-inflating an unchanged bound.
    return CloudColumn(vec4<f32>(radiance, 1.0 - opacity), position, radius, true);
}

fn cloud_uv(clip: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
}

fn cloud_inside(uv: vec2<f32>) -> bool {
    return all(uv >= vec2<f32>(0.0)) && all(uv < vec2<f32>(1.0));
}

fn cloud_row(matrix: mat4x4<f32>, row: u32) -> vec4<f32> {
    return vec4<f32>(matrix[0][row], matrix[1][row], matrix[2][row], matrix[3][row]);
}

fn cloud_depth_at(uv: vec2<f32>) -> f32 {
    let size = textureDimensions(scene_depth);
    let pixel = min(vec2<u32>(uv * vec2<f32>(size)), size - vec2<u32>(1u));
    return textureLoad(scene_depth, vec2<i32>(pixel), 0);
}

fn cloud_finite3(value: vec3<f32>) -> bool {
    return all(abs(value) <= vec3<f32>(3.402823e38));
}

struct PreviousCloudSample {
    column: CloudColumn,
    previous_position: vec3<f32>,
    owner_uv: vec2<f32>,
};

fn cloud_missing_previous() -> PreviousCloudSample {
    return PreviousCloudSample(cloud_missing(), vec3<f32>(0.0), vec2<f32>(0.0));
}

fn cloud_previous_sample(uv: vec2<f32>, background: bool) -> PreviousCloudSample {
    let size = textureDimensions(previous_surface);
    let pixel = vec2<i32>(min(vec2<u32>(uv * vec2<f32>(size)), size - vec2<u32>(1u)));
    let metadata = textureLoad(previous_metadata, pixel, 0);
    var position = textureLoad(previous_depth, pixel, 0).gba;
    var transport = textureLoad(previous_surface, pixel, 0);
    if background {
        position = metadata.rgb;
        transport = textureLoad(previous_background, pixel, 0);
    }
    var radius = metadata.a;
    if !cloud_finite3(position) || !(radius >= 0.0 && radius <= 3.402823e38) {
        return cloud_missing_previous();
    }
    let displacement = temporal.wind_exposure.xyz;
    let moved = position + displacement;
    if any(displacement != vec3<f32>(0.0)) {
        // Enclose the real translated ball around the rounded stored centre.
        // Four epsilon supplies slack for the bound's own arithmetic; a
        // normal-sized floor also covers subnormal addition/flush error.
        let component_error = select(vec3<f32>(0.0),
            max(4.7683716e-7 * (abs(position) + abs(displacement)), vec3<f32>(4.7019774e-38)),
            displacement != vec3<f32>(0.0));
        let bound = radius + component_error.x + component_error.y + component_error.z;
        radius = bitcast<f32>(bitcast<u32>(bound) + 2u);
    }
    if !cloud_finite3(moved) || !(radius <= 3.402823e38) {
        return cloud_missing_previous();
    }
    transport = vec4<f32>(clamp(transport.rgb * temporal.wind_exposure.w, vec3<f32>(0.0), vec3<f32>(65504.0)), transport.a);
    if !cloud_finite3(transport.rgb) || !(abs(transport.a) <= 3.402823e38) {
        return cloud_missing_previous();
    }
    let owner = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size);
    return PreviousCloudSample(CloudColumn(transport, moved, radius, true), position, owner);
}

fn cloud_previous_transform() -> mat4x4<f32> {
    let translation = mat4x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, 1.0, 0.0), vec4<f32>(-temporal.wind_exposure.xyz, 1.0));
    return temporal.previous_view_projection * translation;
}

// Bound the change in projected displacement over the entire finite support.
// Equal views have exactly zero variation, even for long cloud columns.
fn cloud_motion_variation(center: vec3<f32>, radius: f32) -> vec2<f32> {
    let previous = cloud_previous_transform();
    let current = camera.view_proj;
    let point = vec4<f32>(center, 1.0);
    let cw = cloud_row(current, 3u);
    let pw = cloud_row(previous, 3u);
    let cwc = dot(cw, point);
    let pwc = dot(pw, point);
    let cwr = radius * length(cw.xyz);
    let pwr = radius * length(pw.xyz);
    if cwc <= cwr || pwc <= pwr { return vec2<f32>(1.0e30); }
    let denominator = cwc * pwc;
    let minimum = (cwc - cwr) * (pwc - pwr);
    let maximum = (cwc + cwr) * (pwc + pwr);
    var result = vec2<f32>(0.0);
    for (var axis = 0u; axis < 2u; axis++) {
        let pa = cloud_row(previous, axis);
        let da = cloud_row(current, axis) - pa;
        let dw = cw - pw;
        let pac = dot(pa, point);
        let dac = dot(da, point);
        let dwc = dot(dw, point);
        let par = radius * length(pa.xyz);
        let dar = radius * length(da.xyz);
        let dwr = radius * length(dw.xyz);
        let numerator = dac * pwc - pac * dwc;
        let uncertainty = abs(dac) * pwr + abs(pwc) * dar + dar * pwr
            + abs(pac) * dwr + abs(dwc) * par + par * dwr;
        result[axis] = 0.5 * (uncertainty / minimum + abs(numerator) * (maximum - minimum) / (minimum * denominator));
    }
    return result;
}

// The CPU certificate covers the whole affine UV family, rather than
// checking a few ray origins. Reuse the one canonical ray implementation.
fn cloud_parallel_range(uv: vec2<f32>, ray: CloudRay) -> bool {
    let code = (temporal.control.x >> 2u) & 3u;
    if code == 0u { return false; }
    let axis = code - 1u;
    var direction = vec3<f32>(0.0);
    direction[axis] = 1.0;
    var previous_camera = camera;
    previous_camera.view_proj = temporal.previous_view_projection;
    previous_camera.inv_view_proj = temporal.previous_inverse;
    let previous = cloud_ray(uv, previous_camera);
    return cloud_finite3(ray.origin) && cloud_finite3(previous.origin)
        && cloud_finite3(ray.direction) && cloud_finite3(previous.direction)
        && all(abs(ray.direction) == direction)
        && all(previous.direction == ray.direction)
        && ray.origin[axis] == previous.origin[axis]
        && temporal.wind_exposure[axis] == 0.0;
}

fn cloud_endpoint_was_visible(uv: vec2<f32>, depth: f32) -> bool {
    if depth >= 1.0 { return true; }
    let homogeneous = camera.inv_view_proj * vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let previous = temporal.previous_view_projection * vec4<f32>(homogeneous.xyz / homogeneous.w, 1.0);
    let previous_uv = cloud_uv(previous);
    if previous.w <= 0.0 || !cloud_inside(previous_uv) { return false; }
    let size = textureDimensions(previous_depth);
    let pixel = vec2<i32>(min(vec2<u32>(previous_uv * vec2<f32>(size)), size - vec2<u32>(1u)));
    return previous.z / previous.w <= textureLoad(previous_depth, pixel, 0).r;
}

fn cloud_history_column(uv: vec2<f32>, depth: f32, background: bool) -> CloudColumn {
    if temporal.control.x == 0u { return cloud_missing(); }
    // Exact same actual rays and zero advection: this native texel's
    // background contributors keep their original march validity. Never
    // walk into a different previous texel or infer foreground stopping.
    if background && (temporal.control.x & 2u) != 0u {
        let previous = cloud_previous_sample(uv, true).column;
        if !(previous.radius >= 0.0) || !cloud_nonempty(previous) { return cloud_missing(); }
        return previous;
    }
    let ray = cloud_ray(uv, camera);
    let interval = cloud_interval(temporal.layer.xy, ray.origin, ray.direction, temporal.layer.z);
    if interval.y <= interval.x { return cloud_clear(); }
    if !background && !cloud_endpoint_was_visible(uv, depth) { return cloud_missing(); }
    let middle = ray.origin + ray.direction * ((interval.x + interval.y) * 0.5);
    let seed = temporal.previous_view_projection * vec4<f32>(middle - temporal.wind_exposure.xyz, 1.0);
    if seed.w <= 0.0 { return cloud_missing(); }
    var previous_uv = cloud_uv(seed);
    var previous = cloud_missing_previous();
    var motion = vec2<f32>(0.0);
    var previous_anchor = vec2<f32>(0.0);
    for (var iteration = 0u; iteration < 3u; iteration++) {
        if !cloud_inside(previous_uv) { return cloud_missing(); }
        previous = cloud_previous_sample(previous_uv, background);
        let column = previous.column;
        if !(column.radius >= 0.0) || !cloud_nonempty(column) { return cloud_missing(); }
        let projected = camera.view_proj * vec4<f32>(column.position, 1.0);
        let old_projected = temporal.previous_view_projection * vec4<f32>(previous.previous_position, 1.0);
        if !all(abs(projected) <= vec4<f32>(3.402823e38)) || projected.w <= 0.0
            || !all(abs(old_projected) <= vec4<f32>(3.402823e38)) || old_projected.w <= 0.0 {
            return cloud_missing();
        }
        previous_anchor = cloud_uv(old_projected);
        // The texture owns a native pixel integral. Its physical extinction
        // anchor estimates motion; it is not that texture pixel's location.
        motion = cloud_uv(projected) - previous_anchor;
        if iteration < 2u { previous_uv = uv - motion; }
    }
    let column = previous.column;
    let old_center = cloud_previous_transform() * vec4<f32>(column.position, 1.0);
    if !all(abs(old_center) <= vec4<f32>(3.402823e38)) || old_center.w <= 0.0 { return cloud_missing(); }
    // Variation uses the rounded advected support centre. Account for its
    // old-projection offset from the actual saved anchor before using that bound.
    let anchor_rounding = abs(cloud_uv(old_center) - previous_anchor);
    let footprint = abs(previous.owner_uv + motion - uv)
        + cloud_motion_variation(column.position, column.radius) + anchor_rounding;
    if !all(abs(footprint) <= vec2<f32>(3.402823e38))
        || any(footprint > vec2<f32>(0.5) / vec2<f32>(temporal.output_size.xy)) { return cloud_missing(); }
    if !background || !cloud_parallel_range(uv, ray) {
        if distance(column.position, ray.origin) + column.radius > temporal.layer.z { return cloud_missing(); }
        // Orthographic w stays positive behind the eye. The entire retained
        // contributing support must remain forward of the current ray origin.
        if dot(column.position - ray.origin, ray.direction) - column.radius < 0.0 { return cloud_missing(); }
    }
    if !background && depth < 1.0 {
        let plane = cloud_row(camera.view_proj, 2u) - depth * cloud_row(camera.view_proj, 3u);
        if dot(plane, vec4<f32>(column.position, 1.0)) + column.radius * length(plane.xyz) > 0.0 {
            return cloud_missing();
        }
    }
    return column;
}

// A skipped raw cell has no freshly marched centroid. Every native pixel
// touched by its reconstruction lobe must admit the old advected support.
fn cloud_can_skip(cell: vec2<u32>, raw_size: vec2<u32>) -> bool {
    if temporal.control.y == 0u || ((cell.x + cell.y + temporal.control.z) & 1u) == 0u { return false; }
    let size = temporal.output_size.xy;
    let lo = max(vec2<i32>(floor((vec2<f32>(cell) - 0.5 + temporal.jitter.xy) / vec2<f32>(raw_size) * vec2<f32>(size) - 0.5)), vec2<i32>(0));
    let hi = min(vec2<i32>(ceil((vec2<f32>(cell) + 1.5 + temporal.jitter.xy) / vec2<f32>(raw_size) * vec2<f32>(size) - 0.5)), vec2<i32>(size) - vec2<i32>(1));
    for (var y = lo.y; y <= hi.y; y++) {
        for (var x = lo.x; x <= hi.x; x++) {
            let uv = (vec2<f32>(f32(x), f32(y)) + 0.5) / vec2<f32>(size);
            let depth = cloud_depth_at(uv);
            if !cloud_history_column(uv, depth, true).valid { return false; }
            if depth < 1.0 && !cloud_history_column(uv, depth, false).valid { return false; }
        }
    }
    return true;
}
