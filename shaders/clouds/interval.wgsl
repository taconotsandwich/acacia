fn cloud_interval(layer: vec2<f32>, origin: vec3<f32>, direction: vec3<f32>, limit: f32) -> vec2<f32> {
    if abs(direction.y) < 1.0e-6 {
        if origin.y > layer.x && origin.y < layer.x + layer.y {
            return vec2<f32>(0.0, limit);
        }
        return vec2<f32>(0.0);
    }
    let a = (layer.x - origin.y) / direction.y;
    let b = (layer.x + layer.y - origin.y) / direction.y;
    let start = max(min(a, b), 0.0);
    return vec2<f32>(start, max(start, min(max(a, b), limit)));
}
