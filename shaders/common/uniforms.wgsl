// common/uniforms.wgsl - Per-frame camera uniform buffer

struct CameraUniforms {
    view:            mat4x4<f32>,
    proj:            mat4x4<f32>,
    view_proj:       mat4x4<f32>,
    inv_view_proj:   mat4x4<f32>,
    camera_position: vec3<f32>,
    near:            f32,
    far:             f32,
    _padding:        vec3<f32>,
    inv_exposure:    f32,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniforms;
