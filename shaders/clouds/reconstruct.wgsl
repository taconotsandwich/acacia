#import "march.wgsl"
#import "history.wgsl"

fn cloud_raw_column(pixel: vec2<i32>, background: bool) -> CloudColumn {
    let metadata = textureLoad(current_metadata, pixel, 0);
    if metadata.a == -1.0 { return cloud_missing(); }
    let depth = textureLoad(current_depth, pixel, 0);
    if background {
        return CloudColumn(textureLoad(current_background, pixel, 0), metadata.rgb, metadata.a, true);
    }
    return CloudColumn(textureLoad(current_surface, pixel, 0), depth.gba, metadata.a, true);
}

fn cloud_current_column(uv: vec2<f32>, depth: f32, background: bool) -> CloudColumn {
    let size = textureDimensions(current_surface);
    let position = uv * vec2<f32>(size) - 0.5 - temporal.jitter.xy;
    let lo = vec2<i32>(floor(position));
    let fraction = fract(position);
    let ray = cloud_ray(uv, camera);
    let distance = cloud_scene_distance(uv, depth, ray, camera);
    let tolerance = max(1.0, distance * 0.02);
    var column = cloud_missing();
    var total = 0.0;
    for (var y = 0i; y < 2i; y++) {
        for (var x = 0i; x < 2i; x++) {
            let pixel = clamp(lo + vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
            let sample = cloud_raw_column(pixel, background);
            if !sample.valid { continue; }
            var weight = select(1.0 - fraction.x, fraction.x, x == 1i)
                * select(1.0 - fraction.y, fraction.y, y == 1i);
            if !background {
                let sample_depth = textureLoad(current_depth, pixel, 0).r;
                if sample_depth > depth { continue; }
                let sample_distance = cloud_scene_distance(uv, sample_depth, ray, camera);
                weight *= exp(-abs(sample_distance - distance) / tolerance);
            }
            if weight <= 0.0 { continue; }
            if total == 0.0 { column = sample; }
            else { column = cloud_mix(column, sample, weight / (total + weight), false); }
            total += weight;
        }
    }
    return column;
}

fn cloud_current_sample(uv: vec2<f32>, depth: f32, background: bool) -> CloudColumn {
    let size = textureDimensions(current_surface);
    let position = uv * vec2<f32>(size) - 0.5 - temporal.jitter.xy;
    let pixel = clamp(vec2<i32>(round(position)), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
    let sample_uv = (vec2<f32>(pixel) + 0.5 + temporal.jitter.xy) / vec2<f32>(size);
    if any(abs(sample_uv - uv) > vec2<f32>(0.5) / vec2<f32>(temporal.output_size.xy)) { return cloud_missing(); }
    if !background && textureLoad(current_depth, pixel, 0).r > depth { return cloud_missing(); }
    return cloud_raw_column(pixel, background);
}

fn cloud_reconstruct(uv: vec2<f32>, depth: f32, background: bool) -> CloudColumn {
    let current = cloud_current_column(uv, depth, background);
    let previous = cloud_history_column(uv, depth, background);
    let update = cloud_current_sample(uv, depth, background);
    if !previous.valid {
        if update.valid { return update; }
        let size = vec2<f32>(textureDimensions(current_surface));
        let first = (vec2<f32>(0.5) + temporal.jitter.xy) / size;
        let last = (size - vec2<f32>(0.5) + temporal.jitter.xy) / size;
        // Clamping outside the actual raw ray hull invents edge coverage.
        // With no admitted history or native point update, use the same march.
        if any(uv < first) || any(uv > last) {
            let ray = cloud_ray(uv, camera);
            var limit = clouds.optics.z;
            if !background && depth < 1.0 {
                limit = cloud_scene_distance(uv, depth, ray, camera);
            }
            let sample = cloud_march(ray.origin, ray.direction, limit);
            return CloudColumn(sample.transport, sample.position, sample.radius, true);
        }
        if current.valid { return current; }
        return cloud_clear();
    }
    if !update.valid {
        return previous;
    }
    // A clear point sample still contributes to the native pixel integral.
    // Already rejected history takes the fresh-only branch above.
    return cloud_mix(previous, update, temporal.layer.w, true);
}

// Preserve the actual conservative stopper of every source footprint,
// including cells whose transport was reconstructed from retained history.
fn cloud_current_stop(uv: vec2<f32>, depth: f32) -> f32 {
    let size = textureDimensions(current_depth);
    let lo = vec2<i32>(floor(uv * vec2<f32>(size) - 0.5 - temporal.jitter.xy));
    var stop = depth;
    for (var y = 0i; y < 2i; y++) {
        for (var x = 0i; x < 2i; x++) {
            let pixel = clamp(lo + vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
            stop = min(stop, textureLoad(current_depth, pixel, 0).r);
        }
    }
    return stop;
}
