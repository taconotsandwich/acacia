// common/view_ray.wgsl - The world direction through a point of the screen
//
// A sky drawn on the far plane needs only the direction through each pixel.
// Unprojecting through the inverse view-projection loses that direction to
// the camera's position, degrees of it some kilometres up, and to the
// near-degenerate depth rows of the projection. The view-space ray is the one
// direction both screen rows of the projection map to the point, the cross
// product of the two, turned to look down -z as views do; the view's rotation
// alone takes it to the world.

/// The world direction through NDC xy `ndc` of a view with projection
/// `projection` and world-to-view matrix `world_to_view`, left unnormalised:
/// it is linear in `ndc`, so a fullscreen triangle interpolates it exactly.
fn view_ray(ndc: vec2<f32>, projection: mat4x4<f32>, world_to_view: mat4x4<f32>) -> vec3<f32> {
    let rows = transpose(projection);
    let ray = cross(rows[0].xyz - ndc.x * rows[3].xyz, rows[1].xyz - ndc.y * rows[3].xyz);
    let rotation = mat3x3<f32>(world_to_view[0].xyz, world_to_view[1].xyz, world_to_view[2].xyz);
    return transpose(rotation) * select(ray, -ray, ray.z > 0.0);
}
