fn environment_sample_direction(direction: vec3<f32>, sine: f32, cosine: f32) -> vec3<f32> {
    return vec3<f32>(cosine * direction.x - sine * direction.z, direction.y,
        sine * direction.x + cosine * direction.z);
}
