// The camera uniform block, declared once for every engine pass and for
// project shaders (`@acacia/render/camera.wgsl`). The layout matches
// `acacia_material::CameraUniforms`, the buffer each camera job uploads.
// Each importer declares its own binding, because passes bind the block in
// different groups.

struct AcaciaCameraUniforms {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    near: f32,
    far: f32,
    _padding: vec3<f32>,
    // The exposure scene-referred light is multiplied by before it is written
    // to `hdr`. Display-referred colours are written as authored.
    pre_exposure: f32,
};
